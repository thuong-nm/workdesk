//! The admin page's API (`/v1/admin/*`) and the website's anonymous counts (`POST /v1/stats/event`).

use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use workdesk_server::admin::{set_password, SetPassword};
use workdesk_server::ApiError;

use crate::common::*;

const BROWSER: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// The website sends no `Workdesk-Protocol` header (an empty value makes `Api::request` send none).
const NO_PROTOCOL: (&str, &str) = ("workdesk-protocol", "");

/// The `wd_admin=…` pair a sign-in set.
fn session_cookie(resp: &Resp) -> String {
    resp.header("set-cookie")
        .expect("set-cookie")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string()
}

async fn admin(
    api: &Api,
    method: Method,
    path: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> Resp {
    let mut headers = vec![NO_PROTOCOL];
    if let Some(cookie) = cookie {
        headers.push(("cookie", cookie));
    }
    api.request(method, path, None, body, &headers).await
}

async fn login(api: &Api, username: &str, password: &str) -> Resp {
    admin(
        api,
        Method::POST,
        "/v1/admin/login",
        None,
        Some(json!({ "username": username, "password": password })),
    )
    .await
}

/// A beacon as `navigator.sendBeacon` sends it: `text/plain`, no protocol header.
async fn beacon(api: &Api, body: &str, headers: &[(&str, &str)]) -> StatusCode {
    let mut req = api
        .http
        .post(api.server.url("/v1/stats/event"))
        .header("content-type", "text/plain;charset=UTF-8")
        .body(body.to_string());
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    req.send().await.expect("send beacon").status()
}

#[tokio::test]
async fn sign_in_overview_users_and_sign_out() {
    let Some(api) = setup().await else { return };
    let pool = api.server.pool();
    assert_eq!(
        set_password(pool, "Boss", "an old password").await.unwrap(),
        SetPassword::Created
    );
    assert_eq!(
        set_password(pool, "boss", "correct horse").await.unwrap(),
        SetPassword::Changed
    );
    assert!(matches!(
        set_password(pool, "a b", "correct horse").await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        set_password(pool, "boss", "short").await,
        Err(ApiError::Validation(_))
    ));

    // Wrong password, unknown account: the same answer, and no cookie.
    for (user, password) in [("boss", "an old password"), ("nobody", "correct horse")] {
        let refused = login(&api, user, password).await;
        assert_error(&refused, 401, "invalid_credentials");
        assert!(refused.header("set-cookie").is_none());
    }

    // Usernames are case-insensitive; no protocol header is needed.
    let ok = login(&api, "BOSS", "correct horse").await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.text);
    assert_eq!(ok.body, json!({ "username": "boss" }));
    assert_eq!(ok.header("cache-control"), Some("no-store"));
    let set_cookie = ok.header("set-cookie").unwrap();
    for part in [
        "HttpOnly",
        "SameSite=Strict",
        "Path=/v1/admin",
        "Max-Age=43200",
    ] {
        assert!(set_cookie.contains(part), "{set_cookie}");
    }
    assert!(
        !set_cookie.contains("Secure"),
        "the test server's PUBLIC_URL is http"
    );
    let cookie = session_cookie(&ok);

    assert_error(
        &admin(&api, Method::GET, "/v1/admin/me", None, None).await,
        401,
        "unauthorized",
    );
    assert_error(
        &admin(
            &api,
            Method::GET,
            "/v1/admin/me",
            Some("wd_admin=forged"),
            None,
        )
        .await,
        401,
        "unauthorized",
    );
    let me = admin(&api, Method::GET, "/v1/admin/me", Some(&cookie), None).await;
    assert_eq!(me.body, json!({ "username": "boss" }));

    // One account, signed in on one device.
    let user = api.new_user().await;
    let overview = admin(&api, Method::GET, "/v1/admin/overview", Some(&cookie), None).await;
    assert_eq!(overview.status, StatusCode::OK, "{}", overview.text);
    let o = &overview.body;
    assert_eq!(o["days"], 30);
    assert_eq!(o["series"].as_array().unwrap().len(), 30);
    assert_eq!(o["series"][29]["day"], o["to"]);
    assert_eq!(o["series"][29]["signups"], 1);
    for (key, want) in [
        ("total", 1),
        ("new", 1),
        ("active_1d", 1),
        ("devices", 1),
        ("projects", 0),
    ] {
        assert_eq!(o["users"][key], want, "users.{key}: {}", overview.text);
    }
    assert_eq!(
        o["github"],
        Value::Null,
        "STATS_GITHUB_REPO is off in tests"
    );
    let week = admin(
        &api,
        Method::GET,
        "/v1/admin/overview?days=7",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(week.body["series"].as_array().unwrap().len(), 7);
    for bad in ["0", "367", "x"] {
        let resp = admin(
            &api,
            Method::GET,
            &format!("/v1/admin/overview?days={bad}"),
            Some(&cookie),
            None,
        )
        .await;
        assert_error(&resp, 400, "validation");
    }

    let users = admin(&api, Method::GET, "/v1/admin/users", Some(&cookie), None).await;
    assert_eq!(users.body["total"], 1);
    assert_eq!(users.body["users"][0]["email"], user.user["email"]);
    assert_eq!(users.body["users"][0]["devices"], 1);
    assert!(users.body["users"][0]["last_seen_at"].is_i64());

    // Signing out needs a JSON body (no cross-site form can send one) and ends the session.
    let form = api
        .http
        .post(api.server.url("/v1/admin/logout"))
        .header("cookie", &cookie)
        .header("content-type", "application/x-www-form-urlencoded")
        .body("x=1")
        .send()
        .await
        .unwrap();
    assert_eq!(form.status(), StatusCode::BAD_REQUEST);
    let out = admin(
        &api,
        Method::POST,
        "/v1/admin/logout",
        Some(&cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert!(out.header("set-cookie").unwrap().contains("Max-Age=0"));
    assert_error(
        &admin(&api, Method::GET, "/v1/admin/overview", Some(&cookie), None).await,
        401,
        "unauthorized",
    );
    assert_error(
        &admin(&api, Method::GET, "/v1/admin/users", Some(&cookie), None).await,
        401,
        "unauthorized",
    );
}

#[tokio::test]
async fn password_change_signs_out_the_other_sessions() {
    let Some(api) = setup_with(|c| c.rate_limits.admin_login = 100).await else {
        return;
    };
    set_password(api.server.pool(), "boss", "correct horse")
        .await
        .unwrap();
    let a = session_cookie(&login(&api, "boss", "correct horse").await);
    let b = session_cookie(&login(&api, "boss", "correct horse").await);

    let change = |cookie: String, current: &'static str, new: &'static str| {
        let api = &api;
        async move {
            admin(
                api,
                Method::POST,
                "/v1/admin/password",
                Some(&cookie),
                Some(json!({ "current": current, "new": new })),
            )
            .await
        }
    };
    let wrong = change(a.clone(), "wrong password", "battery staple").await;
    assert_error(&wrong, 400, "validation");
    assert!(wrong.body["error"]["fields"]["current"].is_string());
    let short = change(a.clone(), "correct horse", "short").await;
    assert_error(&short, 400, "validation");
    assert!(short.body["error"]["fields"]["new"].is_string());
    assert_eq!(
        change(a.clone(), "correct horse", "battery staple")
            .await
            .status,
        StatusCode::NO_CONTENT
    );

    let me = |cookie: String| {
        let api = &api;
        async move {
            admin(api, Method::GET, "/v1/admin/me", Some(&cookie), None)
                .await
                .status
        }
    };
    assert_eq!(
        me(a.clone()).await,
        StatusCode::OK,
        "the session that changed it stays"
    );
    assert_eq!(me(b.clone()).await, StatusCode::UNAUTHORIZED);
    assert_error(
        &login(&api, "boss", "correct horse").await,
        401,
        "invalid_credentials",
    );
    assert_eq!(
        login(&api, "boss", "battery staple").await.status,
        StatusCode::OK
    );

    // Setting the password on the host signs the account out everywhere.
    set_password(api.server.pool(), "boss", "a third password")
        .await
        .unwrap();
    assert_eq!(me(a).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn sign_in_is_rate_limited() {
    let Some(api) = setup().await else { return };
    for _ in 0..5 {
        assert_error(
            &login(&api, "boss", "guess guess").await,
            401,
            "invalid_credentials",
        );
    }
    let limited = login(&api, "boss", "guess guess").await;
    assert_error(&limited, 429, "rate_limited");
    assert!(limited.header("retry-after").is_some());
}

#[tokio::test]
async fn website_counts_are_anonymous_and_filtered() {
    let Some(api) = setup().await else { return };
    let browser = [("user-agent", BROWSER)];
    for body in [
        r#"{"type":"view","page":"/"}"#,
        r#"{"type":"view","page":"/index.html"}"#,
        r#"{"type":"view","page":"/privacy.html"}"#,
        r#"{"type":"download","os":"windows"}"#,
        // Dropped, still 204:
        r#"{"type":"view","page":"/admin"}"#,
        r#"{"type":"view","page":"https://elsewhere.example/"}"#,
        r#"{"type":"download","os":"beos"}"#,
        r#"{"type":"click"}"#,
        "not json",
    ] {
        assert_eq!(
            beacon(&api, body, &browser).await,
            StatusCode::NO_CONTENT,
            "{body}"
        );
    }
    // Opt-outs and robots are not counted.
    let view = r#"{"type":"view","page":"/"}"#;
    for headers in [
        vec![("user-agent", BROWSER), ("dnt", "1")],
        vec![("user-agent", BROWSER), ("sec-gpc", "1")],
        vec![("user-agent", "Mozilla/5.0 (compatible; bingbot/2.0)")],
        vec![],
    ] {
        assert_eq!(beacon(&api, view, &headers).await, StatusCode::NO_CONTENT);
    }
    // Another browser on the same address is another visitor.
    assert_eq!(
        beacon(
            &api,
            view,
            &[("user-agent", "Mozilla/5.0 (Macintosh) Safari/605.1.15")]
        )
        .await,
        StatusCode::NO_CONTENT
    );

    let rows: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT metric, key, count FROM site_daily_counts ORDER BY metric, key")
            .fetch_all(api.server.pool())
            .await
            .unwrap();
    assert_eq!(
        rows,
        vec![
            ("download".to_string(), "windows".to_string(), 1),
            ("view".to_string(), "/".to_string(), 3),
            ("view".to_string(), "/privacy".to_string(), 1),
            ("visitor".to_string(), String::new(), 2),
        ]
    );

    set_password(api.server.pool(), "boss", "correct horse")
        .await
        .unwrap();
    let cookie = session_cookie(&login(&api, "boss", "correct horse").await);
    let o = admin(
        &api,
        Method::GET,
        "/v1/admin/overview?days=1",
        Some(&cookie),
        None,
    )
    .await
    .body;
    assert_eq!(o["site"]["views"], 4);
    assert_eq!(o["site"]["visitors"], 2);
    assert_eq!(o["site"]["downloads"], 1);
    assert_eq!(o["site"]["pages"], json!({ "/": 3, "/privacy": 1 }));
    assert_eq!(o["site"]["download_os"], json!({ "windows": 1 }));
    assert_eq!(o["series"][0]["views"], 4);
}
