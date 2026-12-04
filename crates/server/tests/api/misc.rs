//! `/healthz`, the `Workdesk-Protocol` header, rate limits and error shapes outside the handlers.

use reqwest::{Method, StatusCode};
use serde_json::json;
use workdesk_server::RateLimits;

use crate::common::*;

#[tokio::test]
async fn healthz_reports_the_database() {
    let Some(api) = setup_without_google().await else {
        return;
    };
    let get = api.get("/healthz").await;
    assert_eq!(get.status, StatusCode::OK);
    assert_eq!(get.body, json!({ "status": "ok", "protocol": 5 }));
    assert_eq!(get.header("workdesk-protocol"), Some("5"));
    let head = api.request(Method::HEAD, "/healthz", None, None, &[]).await;
    assert_eq!(head.status, StatusCode::OK);
    assert!(head.text.is_empty());
    // Not versioned: probes work whatever they announce.
    let probe = api
        .request(
            Method::GET,
            "/healthz",
            None,
            None,
            &[("workdesk-protocol", "7")],
        )
        .await;
    assert_eq!(probe.status, StatusCode::OK);

    // The database goes away.
    api.server.pool().close().await;
    let down = api.get("/healthz").await;
    assert_eq!(down.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(down.body, json!({ "status": "unavailable", "protocol": 5 }));
    assert_eq!(down.header("workdesk-protocol"), Some("5"));
    let head = api.request(Method::HEAD, "/healthz", None, None, &[]).await;
    assert_eq!(head.status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn protocol_version_header() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;

    // Every response carries the server's version: success, JSON errors, HTML pages, redirects, 204.
    let ok = api.get_auth("/v1/sync/pull", &s.access).await;
    assert_eq!(ok.header("workdesk-protocol"), Some("5"));
    assert_eq!(
        api.get("/v1/auth/providers")
            .await
            .header("workdesk-protocol"),
        Some("5")
    );
    assert_error(&api.get("/v1/nope").await, 404, "not_found");
    assert_error(&api.get("/nope").await, 404, "not_found");
    assert_error(&api.get("/v1/sync/pull").await, 401, "unauthorized");
    let page = api
        .browse(&api.server.url("/v1/auth/google/callback?state=x"))
        .await;
    assert_eq!(page.status(), StatusCode::BAD_REQUEST);
    assert_eq!(page.headers()["workdesk-protocol"], "5");
    let redirect = api.browse(&api.start_url()).await;
    assert_eq!(redirect.status(), StatusCode::FOUND);
    assert_eq!(redirect.headers()["workdesk-protocol"], "5");
    let logout = api
        .post_auth("/v1/auth/logout", &api.new_user().await.access, None)
        .await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert_eq!(logout.header("workdesk-protocol"), Some("5"));

    // Every supported version (2, 3, 4 and N = 5) is served (the sync tests check what each version sees). The answer
    // always carries the server's version.
    for version in ["2", "3", "4", "5"] {
        for (method, path) in [
            (Method::GET, "/v1/sync/pull"),
            (Method::POST, "/v1/sync/push"),
            (Method::GET, "/v1/auth/me"),
        ] {
            let resp = api
                .request(
                    method.clone(),
                    path,
                    Some(&s.access),
                    (method == Method::POST).then(|| json!({ "records": [] })),
                    &[("workdesk-protocol", version)],
                )
                .await;
            assert_eq!(
                resp.status,
                StatusCode::OK,
                "{version:?} {path}: {}",
                resp.text
            );
            assert_eq!(resp.header("workdesk-protocol"), Some("5"));
        }
    }
    // The project routes exist from version 3 on: a version-2 client gets what it got before, a 404.
    let projects = api.get_auth("/v1/projects", &s.access).await;
    assert_eq!(projects.status, StatusCode::OK, "{}", projects.text);
    let v2 = api
        .request(
            Method::GET,
            "/v1/projects",
            Some(&s.access),
            None,
            &[("workdesk-protocol", "2")],
        )
        .await;
    assert_error(&v2, 404, "not_found");

    // Anything outside [2, N] is refused before anything else (even authentication), and so is a request without
    // the header (version 1, no longer served).
    for bad in [
        "1",
        "",
        "6",
        "0",
        "-1",
        "one",
        "1.0",
        "2.0",
        "3.0",
        "4.0",
        "5.0",
        "99999999999",
    ] {
        for (method, path, token) in [
            (Method::GET, "/v1/sync/pull", Some(s.access.as_str())),
            (Method::POST, "/v1/sync/push", Some(s.access.as_str())),
            (Method::POST, "/v1/auth/refresh", None),
            (Method::GET, "/v1/auth/providers", None),
            (Method::GET, "/v1/projects", Some(s.access.as_str())),
            (Method::GET, "/v1/unknown", None),
        ] {
            let resp = api
                .request(
                    method.clone(),
                    path,
                    token,
                    Some(json!({})),
                    &[("workdesk-protocol", bad)],
                )
                .await;
            assert_error(&resp, 426, "unsupported_protocol");
            assert_eq!(
                resp.body["error"]["message"],
                "Update Workdesk to keep syncing."
            );
        }
    }
}

#[tokio::test]
async fn rate_limits_per_client_ip() {
    let Some(api) = setup().await else { return };
    let limits = RateLimits::default();
    assert_eq!(
        (
            limits.google_start,
            limits.google_callback,
            limits.google_exchange,
            limits.refresh
        ),
        (20, 20, 10, 30)
    );

    // POST /v1/auth/refresh: 30 per minute.
    for _ in 0..30 {
        assert_error(
            &api.post("/v1/auth/refresh", json!({ "refresh_token": "x" }))
                .await,
            401,
            "invalid_token",
        );
    }
    let limited = api
        .post("/v1/auth/refresh", json!({ "refresh_token": "x" }))
        .await;
    assert_error(&limited, 429, "rate_limited");
    let retry_after: u64 = limited
        .header("retry-after")
        .and_then(|v| v.parse().ok())
        .expect("Retry-After");
    assert!((1..=60).contains(&retry_after), "{retry_after}");

    // POST /v1/auth/google/exchange: 10 per minute.
    for _ in 0..10 {
        assert_error(
            &api.exchange("unknown", VERIFIER, "dev").await,
            401,
            "invalid_token",
        );
    }
    assert_error(
        &api.exchange("unknown", VERIFIER, "dev").await,
        429,
        "rate_limited",
    );

    // GET /v1/auth/google/start and /callback: 20 per minute each.
    for _ in 0..20 {
        assert_eq!(
            api.browse(&api.start_url()).await.status(),
            StatusCode::FOUND
        );
    }
    let start = api.browse(&api.start_url()).await;
    assert_eq!(start.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(start.headers().contains_key("retry-after"));
    let callback_url = api
        .server
        .url("/v1/auth/google/callback?code=x&state=unknown");
    for _ in 0..20 {
        assert_eq!(
            api.browse(&callback_url).await.status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        api.browse(&callback_url).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );

    // Other endpoints are not limited.
    assert_eq!(api.get("/v1/auth/providers").await.status, StatusCode::OK);
}

async fn refresh_via(api: &Api, header: &str, ip: &str) -> Resp {
    api.request(
        Method::POST,
        "/v1/auth/refresh",
        None,
        Some(json!({ "refresh_token": "x" })),
        &[(header, ip)],
    )
    .await
}

async fn refresh(api: &Api, xff: &str) -> Resp {
    refresh_via(api, "x-forwarded-for", xff).await
}

#[tokio::test]
async fn forwarded_addresses_are_used_only_behind_a_trusted_proxy() {
    let small = |c: &mut workdesk_server::Config| {
        c.rate_limits.refresh = 2;
    };

    let Some(trusting) = setup_with(|c| {
        small(c);
        c.trust_proxy = true;
    })
    .await
    else {
        return;
    };
    assert_error(
        &refresh(&trusting, "203.0.113.50, 198.51.100.1").await,
        401,
        "invalid_token",
    );
    assert_error(
        &refresh(&trusting, "203.0.113.51, 198.51.100.1").await,
        401,
        "invalid_token",
    );
    assert_error(
        &refresh(&trusting, "203.0.113.52, 198.51.100.1").await,
        429,
        "rate_limited",
    );
    // The right-most (proxy-appended) address is the key; the spoofable left part is ignored.
    assert_error(
        &refresh(&trusting, "203.0.113.50, 198.51.100.2").await,
        401,
        "invalid_token",
    );
    // X-Real-IP when there is no X-Forwarded-For.
    assert_error(
        &refresh_via(&trusting, "x-real-ip", "198.51.100.3").await,
        401,
        "invalid_token",
    );
    assert_error(
        &refresh_via(&trusting, "x-real-ip", "198.51.100.3").await,
        401,
        "invalid_token",
    );
    assert_error(
        &refresh_via(&trusting, "x-real-ip", "198.51.100.3").await,
        429,
        "rate_limited",
    );

    let Some(direct) = setup_with(small).await else {
        return;
    };
    assert_error(
        &refresh(&direct, "198.51.100.1").await,
        401,
        "invalid_token",
    );
    assert_error(
        &refresh(&direct, "198.51.100.2").await,
        401,
        "invalid_token",
    );
    assert_error(&refresh(&direct, "198.51.100.3").await, 429, "rate_limited");
}

#[tokio::test]
async fn error_shapes_outside_the_handlers() {
    let Some(api) = setup().await else { return };
    let wrong_method = api.get("/v1/sync/push").await;
    assert_error(&wrong_method, 405, "method_not_allowed");
    assert!(wrong_method.headers.contains_key("allow"));

    let no_content_type = api
        .http
        .post(api.server.url("/v1/auth/refresh"))
        .header("workdesk-protocol", "2")
        .body(r#"{"refresh_token":"x"}"#)
        .send()
        .await
        .expect("send");
    assert_eq!(no_content_type.status(), StatusCode::BAD_REQUEST);
    let body: serde_json::Value = no_content_type.json().await.expect("json");
    assert_eq!(body["error"]["code"], "validation");
    assert!(body["error"]["fields"]["body"].is_string());

    let empty = api
        .request(
            Method::POST,
            "/v1/auth/refresh",
            None,
            None,
            &[("content-type", "application/json")],
        )
        .await;
    assert_field_error(&empty, "body");
}
