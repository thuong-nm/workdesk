//! Sessions: refresh-token rotation and reuse detection, logout, me, access tokens.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::StatusCode;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use workdesk_server::security::JwtKeys;

use crate::common::*;

async fn refresh(api: &Api, token: &str) -> Resp {
    api.post("/v1/auth/refresh", json!({ "refresh_token": token }))
        .await
}

#[tokio::test]
async fn refresh_rotates_and_a_reused_token_revokes_the_session() {
    let Some(api) = setup().await else { return };
    let id = Uuid::new_v4().simple().to_string();
    let (sub, email) = (format!("sub-{id}"), format!("u-{id}@example.com"));
    let s1 = api.sign_in_as(&sub, &email, "dev-a").await;
    // The same Google account on another device: the same user, another session.
    let other_device = api.sign_in_as(&sub, &email, "dev-b").await;
    assert_eq!(other_device.user["id"], s1.user["id"]);
    assert_ne!(other_device.session_id, s1.session_id);

    // Rotation: a new refresh token for the same session, every time.
    let r2 = refresh(&api, &s1.refresh).await;
    assert_eq!(r2.status, StatusCode::OK, "{}", r2.text);
    let s2 = Session::from_tokens(&r2.body);
    assert_ne!(s2.refresh, s1.refresh);
    assert_eq!(s2.session_id, s1.session_id);
    assert_eq!(s2.user, s1.user);
    assert_eq!(r2.body["expires_in"], 900);
    let s3 = Session::from_tokens(&refresh(&api, &s2.refresh).await.body);
    assert_eq!(
        api.get_auth("/v1/auth/me", &s3.access).await.status,
        StatusCode::OK
    );

    // Presenting a rotated token again revokes the whole session.
    assert_error(&refresh(&api, &s1.refresh).await, 401, "token_reused");
    assert_error(&refresh(&api, &s3.refresh).await, 401, "invalid_token");
    assert_error(
        &api.get_auth("/v1/auth/me", &s3.access).await,
        401,
        "unauthorized",
    );
    assert_error(
        &api.get_auth("/v1/sync/pull", &s1.access).await,
        401,
        "unauthorized",
    );

    // Other sessions of the account are not affected.
    assert_eq!(
        api.get_auth("/v1/auth/me", &other_device.access)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        refresh(&api, &other_device.refresh).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn unknown_expired_and_malformed_refresh_tokens() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    assert_error(
        &refresh(&api, "definitely-not-a-token").await,
        401,
        "invalid_token",
    );
    assert_error(&refresh(&api, "").await, 401, "invalid_token");
    assert_field_error(
        &api.post("/v1/auth/refresh", json!({})).await,
        "refresh_token",
    );
    assert_field_error(
        &api.post("/v1/auth/refresh", json!({ "refresh_token": 5 }))
            .await,
        "refresh_token",
    );

    // Stored hashed, 30 days.
    let hash = Sha256::digest(s.refresh.as_bytes()).to_vec();
    let days: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM expires_at - created_at)::float8 / 86400 FROM refresh_tokens WHERE token_hash = $1",
    )
    .bind(&hash)
    .fetch_one(api.server.pool())
    .await
    .expect("refresh token row");
    assert!((days - 30.0).abs() < 0.01, "{days}");

    sqlx::query(
        "UPDATE refresh_tokens SET expires_at = now() - interval '1 second' WHERE token_hash = $1",
    )
    .bind(&hash)
    .execute(api.server.pool())
    .await
    .expect("expire");
    assert_error(&refresh(&api, &s.refresh).await, 401, "invalid_token");
}

#[tokio::test]
async fn logout_revokes_the_session_at_once() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let other = api
        .sign_in_as("sub-logout-other", "logout-other@example.com", "dev-other")
        .await;
    assert_error(
        &api.post("/v1/auth/logout", json!({})).await,
        401,
        "unauthorized",
    );

    let resp = api.post_auth("/v1/auth/logout", &s.access, None).await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT, "{}", resp.text);
    assert_eq!(
        resp.header("workdesk-protocol"),
        Some(current_protocol().as_str())
    );
    let me = api.get_auth("/v1/auth/me", &s.access).await;
    assert_error(&me, 401, "unauthorized");
    assert_eq!(me.header("www-authenticate"), Some("Bearer"));
    assert_error(&refresh(&api, &s.refresh).await, 401, "invalid_token");
    assert_error(
        &api.post_auth("/v1/auth/logout", &s.access, None).await,
        401,
        "unauthorized",
    );

    assert_eq!(
        api.get_auth("/v1/auth/me", &other.access).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn me_and_access_tokens() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let me = api.get_auth("/v1/auth/me", &s.access).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body, json!({ "user": s.user }));

    // Claims: sub = user id, sid = session id, 15 minutes.
    let payload = s.access.split('.').nth(1).expect("jwt payload");
    let claims: Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).expect("base64")).expect("json");
    assert_eq!(claims["sub"], s.user["id"]);
    assert_eq!(claims["sid"], s.session_id.as_str());
    assert_eq!(
        claims["exp"].as_i64().expect("exp") - claims["iat"].as_i64().expect("iat"),
        900
    );
    let header = s.access.split('.').next().expect("jwt header");
    let header: Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(header).expect("base64")).expect("json");
    assert_eq!(header["alg"], "HS256");

    // Missing, malformed, tampered tokens; a refresh token is not an access token.
    assert_error(&api.get("/v1/auth/me").await, 401, "unauthorized");
    for bad in ["garbage", s.refresh.as_str()] {
        assert_error(&api.get_auth("/v1/auth/me", bad).await, 401, "unauthorized");
    }
    let mut tampered = s.access.clone();
    tampered.push('x');
    assert_error(
        &api.get_auth("/v1/auth/me", &tampered).await,
        401,
        "unauthorized",
    );
    // Validly signed, but for a session that does not exist, or a session of another user.
    let keys = JwtKeys::new(&api.server.state.config.jwt_secret);
    let session_id = Uuid::parse_str(&s.session_id).expect("session uuid");
    for (user, session) in [(s.user_id(), Uuid::new_v4()), (Uuid::new_v4(), session_id)] {
        let token = keys.issue(user, session).expect("issue");
        assert_error(
            &api.get_auth("/v1/auth/me", &token).await,
            401,
            "unauthorized",
        );
    }
    let token = keys.issue(s.user_id(), session_id).expect("issue");
    assert_eq!(
        api.get_auth("/v1/auth/me", &token).await.status,
        StatusCode::OK
    );
}
