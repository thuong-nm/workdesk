//! Sign in with Google: `/v1/auth/providers`, `/v1/auth/google/{start,callback,exchange}` against the fake Google.

use reqwest::StatusCode;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use workdesk_server::oauth::pkce_challenge;

use crate::common::*;

fn is_html(resp: &reqwest::Response) -> bool {
    resp.headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"))
}

async fn count(api: &Api, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(api.server.pool())
        .await
        .expect("count")
}

#[tokio::test]
async fn providers_and_google_routes_follow_the_configuration() {
    let Some(off) = setup_without_google().await else {
        return;
    };
    let resp = off.get("/v1/auth/providers").await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.body, json!({ "providers": [] }));
    // Google off: the browser routes answer a 404 page, the API route a 404 error.
    let start = off.browse(&off.start_url()).await;
    assert_eq!(start.status(), StatusCode::NOT_FOUND);
    assert!(is_html(&start));
    let callback = off
        .browse(&off.server.url("/v1/auth/google/callback?code=x&state=y"))
        .await;
    assert_eq!(callback.status(), StatusCode::NOT_FOUND);
    assert!(is_html(&callback));
    assert_error(
        &off.exchange("code", VERIFIER, "dev-a").await,
        404,
        "not_found",
    );

    let Some(on) = setup().await else { return };
    let resp = on.get("/v1/auth/providers").await;
    assert_eq!(resp.body, json!({ "providers": ["google"] }));
}

#[tokio::test]
async fn full_sign_in_flow() {
    let Some(api) = setup().await else { return };
    api.google().set_user(
        "google-sub-full",
        "  Ada.Lovelace@Example.COM ",
        "Ada Lovelace",
    );

    // start → Google with the server's own state, nonce and PKCE challenge.
    let start = api.browse(&api.start_url()).await;
    assert_eq!(start.status(), StatusCode::FOUND);
    assert_eq!(start.headers()["cache-control"], "no-store");
    let to_google = location(start.headers());
    assert!(to_google.as_str().starts_with(&api.google().base_url));
    assert_eq!(
        param(&to_google, "client_id").as_deref(),
        Some(api.google().config().client_id.as_str())
    );
    assert_eq!(
        param(&to_google, "redirect_uri").as_deref(),
        Some(api.server.url("/v1/auth/google/callback").as_str())
    );
    assert_eq!(param(&to_google, "response_type").as_deref(), Some("code"));
    assert_eq!(
        param(&to_google, "scope").as_deref(),
        Some("openid email profile")
    );
    assert_eq!(
        param(&to_google, "prompt").as_deref(),
        Some("select_account")
    );
    assert_eq!(
        param(&to_google, "code_challenge_method").as_deref(),
        Some("S256")
    );
    let google_state = param(&to_google, "state").expect("state");
    assert_ne!(
        google_state, APP_STATE,
        "the server uses its own state with Google"
    );
    assert_ne!(
        param(&to_google, "code_challenge").as_deref(),
        Some(pkce_challenge(VERIFIER).as_str())
    );
    assert!(param(&to_google, "nonce").is_some_and(|n| n.len() >= 32));

    // Google → callback → the app's loopback URI with a one-time code and the app's state.
    let consent = api.browse(to_google.as_str()).await;
    let callback = api.browse(location(consent.headers()).as_str()).await;
    assert_eq!(callback.status(), StatusCode::FOUND);
    let to_app = location(callback.headers());
    assert!(to_app.as_str().starts_with(APP_REDIRECT));
    assert_eq!(param(&to_app, "state").as_deref(), Some(APP_STATE));
    assert!(param(&to_app, "error").is_none());
    let code = param(&to_app, "code").expect("code");
    assert_eq!(code.len(), 43, "32 random bytes, base64url");
    // Stored hashed only.
    let hashed: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth_flows WHERE code_hash = $1")
        .bind(Sha256::digest(code.as_bytes()).to_vec())
        .fetch_one(api.server.pool())
        .await
        .expect("count");
    assert_eq!(hashed, 1);

    // exchange → Tokens.
    let resp = api.exchange(&code, VERIFIER, "dev-laptop").await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.text);
    let tokens = &resp.body;
    let user = &tokens["user"];
    assert_eq!(user["email"], "ada.lovelace@example.com");
    assert_eq!(user["name"], "Ada Lovelace");
    let user_id = Uuid::parse_str(user["id"].as_str().expect("id")).expect("uuid");
    let workspace_id =
        Uuid::parse_str(user["workspace_id"].as_str().expect("workspace_id")).expect("uuid");
    assert_ne!(user_id, workspace_id);
    let created_at = user["created_at"].as_i64().expect("created_at ms");
    assert!((chrono::Utc::now().timestamp_millis() - created_at).abs() < 60_000);
    // No picture claim: no avatar (avatars.rs).
    assert_eq!(user["avatar"], "");
    assert_eq!(user["avatar_custom"], false);
    assert_eq!(user.as_object().map(|o| o.len()), Some(7), "{user}");
    assert_eq!(tokens["expires_in"], 900);
    assert_eq!(tokens["refresh_token"].as_str().map(str::len), Some(43));
    let session = Session::from_tokens(tokens);
    let device: (String, String) =
        sqlx::query_as("SELECT device_id, device_name FROM sessions WHERE id = $1")
            .bind(Uuid::parse_str(&session.session_id).expect("session uuid"))
            .fetch_one(api.server.pool())
            .await
            .expect("session row");
    assert_eq!(
        device,
        ("dev-laptop".to_string(), "Device dev-laptop".to_string())
    );

    // The access token works.
    let me = api.get_auth("/v1/auth/me", &session.access).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body, json!({ "user": user }));

    // Signing in again with the same Google account: same user and workspace, a new session.
    let again = Session::from_tokens(&api.sign_in_tokens("dev-desktop").await);
    assert_eq!(again.user, *user);
    assert_ne!(again.session_id, session.session_id);
    assert_eq!(count(&api, "SELECT count(*) FROM users").await, 1);
}

#[tokio::test]
async fn a_wrong_verifier_burns_the_code() {
    let Some(api) = setup().await else { return };
    let to_app = api.browser_flow().await;
    let code = param(&to_app, "code").expect("code");
    let wrong = api.exchange(&code, &"w".repeat(43), "dev-a").await;
    assert_error(&wrong, 401, "invalid_token");
    // Burnt by the failed attempt.
    assert_error(
        &api.exchange(&code, VERIFIER, "dev-a").await,
        401,
        "invalid_token",
    );
    assert_eq!(count(&api, "SELECT count(*) FROM sessions").await, 0);
}

#[tokio::test]
async fn codes_are_single_use_and_expire() {
    let Some(api) = setup().await else { return };

    // Used.
    let code = param(&api.browser_flow().await, "code").expect("code");
    assert_eq!(
        api.exchange(&code, VERIFIER, "dev-a").await.status,
        StatusCode::OK
    );
    assert_error(
        &api.exchange(&code, VERIFIER, "dev-a").await,
        401,
        "invalid_token",
    );

    // Expired (valid for 2 minutes).
    let code = param(&api.browser_flow().await, "code").expect("code");
    sqlx::query(
        "UPDATE oauth_flows SET code_expires_at = now() - interval '1 second' WHERE code_hash = $1",
    )
    .bind(Sha256::digest(code.as_bytes()).to_vec())
    .execute(api.server.pool())
    .await
    .expect("expire");
    assert_error(
        &api.exchange(&code, VERIFIER, "dev-a").await,
        401,
        "invalid_token",
    );

    // Unknown.
    assert_error(
        &api.exchange("made-up-code", VERIFIER, "dev-a").await,
        401,
        "invalid_token",
    );

    // Malformed input is a 400 and does not burn the code.
    let code = param(&api.browser_flow().await, "code").expect("code");
    assert_field_error(
        &api.exchange(&code, "short", "dev-a").await,
        "code_verifier",
    );
    assert_field_error(
        &api.exchange(&code, VERIFIER, &"d".repeat(65)).await,
        "device_id",
    );
    let long_name = api
        .post(
            "/v1/auth/google/exchange",
            json!({ "code": code, "code_verifier": VERIFIER, "device_id": "d", "device_name": "n".repeat(101) }),
        )
        .await;
    assert_field_error(&long_name, "device_name");
    assert_field_error(
        &api.post(
            "/v1/auth/google/exchange",
            json!({ "code_verifier": VERIFIER }),
        )
        .await,
        "code",
    );
    assert_eq!(
        api.exchange(&code, VERIFIER, "dev-a").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn id_token_checks_redirect_to_the_app_with_an_error() {
    let Some(api) = setup().await else { return };
    let base = json!({ "sub": "sub-bad", "email": "bad@example.com", "email_verified": true, "name": "B" });
    let with = |patch: Value| {
        let mut claims = base.clone();
        for (k, v) in patch.as_object().expect("object") {
            claims[k] = v.clone();
        }
        claims
    };
    let past = chrono::Utc::now().timestamp() - 10;
    for (claims, error) in [
        (
            with(json!({ "iss": "https://evil.example" })),
            "provider_error",
        ),
        (
            with(json!({ "aud": "someone-else.apps.googleusercontent.com" })),
            "provider_error",
        ),
        (with(json!({ "exp": past })), "provider_error"),
        (
            with(json!({ "nonce": "not-the-flows-nonce" })),
            "provider_error",
        ),
        (with(json!({ "nonce": null })), "provider_error"),
        (
            with(json!({ "email_verified": false })),
            "email_not_verified",
        ),
        (json!({ "deny": true }), "access_denied"),
    ] {
        api.google().set_claims(claims.clone());
        let to_app = api.browser_flow().await;
        assert_eq!(param(&to_app, "error").as_deref(), Some(error), "{claims}");
        assert!(param(&to_app, "code").is_none(), "{claims}");
    }
    // Any other error from Google is a provider error.
    let start = api.browse(&api.start_url()).await;
    let google_state = param(&location(start.headers()), "state").expect("state");
    let refused = api
        .browse(&format!(
            "{}?error=invalid_request&state={google_state}",
            api.server.url("/v1/auth/google/callback")
        ))
        .await;
    assert_eq!(
        param(&location(refused.headers()), "error").as_deref(),
        Some("provider_error")
    );
    assert_eq!(
        count(&api, "SELECT count(*) FROM users").await,
        0,
        "no account was created"
    );
}

#[tokio::test]
async fn invalid_start_requests_get_a_400_page() {
    let Some(api) = setup().await else { return };
    let challenge = pkce_challenge(VERIFIER);
    let valid = [
        ("redirect_uri", APP_REDIRECT),
        ("state", APP_STATE),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
    ];
    let with = |key: &str, value: Option<&'static str>| -> Vec<(String, String)> {
        valid
            .iter()
            .filter(|(k, _)| *k != key || value.is_some())
            .map(|(k, v)| {
                let v = if *k == key {
                    value.unwrap_or_default()
                } else {
                    v
                };
                (k.to_string(), v.to_string())
            })
            .collect()
    };
    let cases = [
        with("redirect_uri", Some("https://127.0.0.1:9/callback")),
        with("redirect_uri", Some("http://127.0.0.1/callback")),
        with("redirect_uri", Some("http://evil.example:9/callback")),
        with("redirect_uri", Some("http://127.0.0.1:9/callback?x=1")),
        with("redirect_uri", Some("http://127.0.0.1:9/callback#f")),
        with("redirect_uri", None),
        with("state", Some("short")),
        with("state", Some("has spaces in it")),
        with("state", None),
        with("code_challenge", Some("too-short")),
        with("code_challenge", None),
        with("code_challenge_method", Some("plain")),
        with("code_challenge_method", None),
    ];
    for params in cases {
        let pairs: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let resp = api.browse(&api.start_url_with(&pairs)).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{pairs:?}");
        assert!(is_html(&resp), "{pairs:?}");
        assert_eq!(
            resp.headers()["workdesk-protocol"],
            current_protocol().as_str()
        );
    }
    // A malformed query string still gets the page, not a JSON error.
    for path in [
        "/v1/auth/google/start?redirect_uri=%zz&state=%&code_challenge",
        "/v1/auth/google/start",
    ] {
        let resp = api.browse(&api.server.url(path)).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{path}");
        assert!(is_html(&resp), "{path}");
    }
    // The loopback forms the contract allows.
    for ok in ["http://localhost:9/cb", "http://[::1]:9/cb"] {
        let pairs: Vec<(String, String)> = with("redirect_uri", Some(ok));
        let pairs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            api.browse(&api.start_url_with(&pairs)).await.status(),
            StatusCode::FOUND,
            "{ok}"
        );
    }
    assert_eq!(
        count(&api, "SELECT count(*) FROM oauth_flows").await,
        2,
        "invalid starts store nothing"
    );
}

#[tokio::test]
async fn unknown_used_or_expired_flows_get_a_400_page() {
    let Some(api) = setup().await else { return };
    // Replayed callback.
    let start = api.browse(&api.start_url()).await;
    let consent = api.browse(location(start.headers()).as_str()).await;
    let callback_url = location(consent.headers());
    assert_eq!(
        api.browse(callback_url.as_str()).await.status(),
        StatusCode::FOUND
    );
    let replay = api.browse(callback_url.as_str()).await;
    assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
    assert!(is_html(&replay));

    // Unknown / missing state.
    for path in [
        "/v1/auth/google/callback?code=x&state=unknown-state",
        "/v1/auth/google/callback?code=x",
    ] {
        let resp = api.browse(&api.server.url(path)).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{path}");
        assert!(is_html(&resp));
    }

    // Expired flow (10 minutes).
    let start = api.browse(&api.start_url()).await;
    let consent = api.browse(location(start.headers()).as_str()).await;
    sqlx::query(
        "UPDATE oauth_flows SET expires_at = now() - interval '1 second' WHERE callback_at IS NULL",
    )
    .execute(api.server.pool())
    .await
    .expect("expire");
    let expired = api.browse(location(consent.headers()).as_str()).await;
    assert_eq!(expired.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_different_sub_with_the_same_email_gets_a_separate_account() {
    let Some(api) = setup().await else { return };
    let first = api
        .sign_in_as("sub-first", "shared@example.com", "dev-a")
        .await;
    let first_records = vec![
        record(
            &first,
            "workspaces",
            &first.workspace_id(),
            &hlc(1_000, 0),
            "dev-a",
            json!({ "name": "First's" }),
        ),
        record(
            &first,
            "board_tasks",
            "t-first",
            &hlc(1_001, 0),
            "dev-a",
            json!({ "title": "private" }),
        ),
    ];
    assert_eq!(
        seqs(&api.push_ok(&first.access, first_records).await).len(),
        2
    );
    let first_pull = api.pull(&first.access, 0, None).await;

    // The organisation gives the address to someone else: another Google account (another `sub`), here also
    // differently cased. They get a new account and workspace, never the first one's.
    let second = api
        .sign_in_as("sub-second", "Shared@Example.com", "dev-b")
        .await;
    assert_ne!(second.user["id"], first.user["id"]);
    assert_ne!(second.workspace_id(), first.workspace_id());
    assert_eq!(second.user["email"], "shared@example.com");
    assert_eq!(
        api.pull(&second.access, 0, None).await,
        json!({ "records": [], "next_seq": 0, "has_more": false }),
        "the second account sees none of the first account's records"
    );
    // Its own pushes stay its own.
    let mut theirs = record(
        &second,
        "board_tasks",
        "t-second",
        &hlc(2_000, 0),
        "dev-b",
        json!({ "title": "mine" }),
    );
    api.push_ok(&second.access, vec![theirs.clone()]).await;
    let second_pull = api.pull(&second.access, 0, None).await;
    let pulled = second_pull["records"].as_array().expect("records");
    assert_eq!(pulled.len(), 1);
    assert_eq!(pulled[0]["id"], "t-second");
    theirs["workspace_id"] = json!(first.workspace_id());
    // Version 3: refused (not a workspace of this account); version 2: invalid.
    let refused = api.push_ok(&second.access, vec![theirs.clone()]).await;
    assert_eq!(refused["refused"][0]["reason"], "not_member");
    assert_eq!(refused["accepted"], json!([]));
    assert_field_error(
        &api.push_in("2", &second.access, vec![theirs]).await,
        "records[0].workspace_id",
    );
    assert_eq!(api.pull(&first.access, 0, None).await, first_pull);

    // Each `sub` keeps finding its own account; the stored email follows the Google account's address.
    let first_again = api
        .sign_in_as("sub-first", "renamed@example.com", "dev-c")
        .await;
    assert_eq!(first_again.user["id"], first.user["id"]);
    assert_eq!(first_again.user["email"], "renamed@example.com");
    assert_eq!(api.pull(&first_again.access, 0, None).await, first_pull);
    let second_again = api
        .sign_in_as("sub-second", "shared@example.com", "dev-d")
        .await;
    assert_eq!(second_again.user["id"], second.user["id"]);
    let identity_email: String = sqlx::query_scalar(
        "SELECT email FROM user_identities WHERE provider = 'google' AND subject = 'sub-first'",
    )
    .fetch_one(api.server.pool())
    .await
    .expect("identity");
    assert_eq!(identity_email, "renamed@example.com");
    assert_eq!(count(&api, "SELECT count(*) FROM users").await, 2);
    assert_eq!(count(&api, "SELECT count(*) FROM user_identities").await, 2);
}
