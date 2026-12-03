//! The account client against a small in-process mock of the sync server (`docs/sync-protocol.md`).
//! Every token, refresh token and sign-in code the mock issues contains "SECRET", so tests can check that none of
//! them leaks into `Debug` output or error messages.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::extract::{Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use serde_json::{json, Value};
use sha2::Digest as _;
use tokio::sync::oneshot;
use workdesk_core::account::{
    ApiClient, ApiError, AuthState, CancellationToken, ClientOptions, CredentialStore,
    MemoryCredentialStore,
};
use workdesk_core::sync::{SyncRecord, SyncTransport, TransportError, PROTOCOL_VERSION};

const USER_ID: &str = "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b";
const WORKSPACE_ID: &str = "0190a2b4-5c6d-7e8f-9a0b-000000000001";
const GOOGLE_CODE: &str = "one-time-code-SECRET";

// ------------------------------------------------------------------------------------------- mock server

#[derive(Default)]
struct Inner {
    valid_access: HashSet<String>,
    current_refresh: Option<String>,
    rotated: HashSet<String>,
    issued: u32,
    refresh_calls: u32,
    refresh_delay: Duration,
    pull_delay: Duration,
    /// (method + path, Workdesk-Protocol header, User-Agent) of every request.
    requests: Vec<(String, Option<String>, Option<String>)>,
    pushes: Vec<Value>,
    pulls: Vec<HashMap<String, String>>,
    logouts: u32,
    challenge: Option<String>,
    google_error: Option<String>,
    exchanges: Vec<Value>,
    /// path → answer given instead of the real handler's.
    forced: HashMap<String, Forced>,
    /// The session every issued token belongs to; a refresh stays in its token's session.
    session_of: HashMap<String, u32>,
    sessions: u32,
    /// Logouts wait for this before they are handled.
    logout_gate: Option<Arc<tokio::sync::Notify>>,
    /// Who the next new session belongs to (default: [`user`]).
    next_user: Option<Value>,
    /// Who each session belongs to.
    user_of: HashMap<u32, Value>,
}

/// A canned answer: status, extra headers, body.
type Forced = (u16, Vec<(&'static str, String)>, String);

#[derive(Clone, Default)]
struct Mock(Arc<Mutex<Inner>>);

impl Mock {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap()
    }

    /// A new session's tokens (the previous refresh token stops being current).
    fn issue(&self) -> Value {
        self.issue_in(None)
    }

    /// Tokens of `session` (a refresh), or of a new session.
    fn issue_in(&self, session: Option<u32>) -> Value {
        let mut i = self.lock();
        let session = session.unwrap_or_else(|| {
            i.sessions += 1;
            let s = i.sessions;
            let who = i.next_user.clone().unwrap_or_else(user);
            i.user_of.insert(s, who);
            s
        });
        i.issued += 1;
        let n = i.issued;
        let access = format!("access-{n}-SECRET");
        let refresh = format!("refresh-{n}-SECRET");
        i.valid_access.insert(access.clone());
        i.current_refresh = Some(refresh.clone());
        i.session_of.insert(access.clone(), session);
        i.session_of.insert(refresh.clone(), session);
        json!({
            "user": i.user_of[&session],
            "access_token": access,
            "refresh_token": refresh,
            "expires_in": 900,
            "session_id": "0190a2b4-5c6d-7e8f-9a0b-0000000000aa",
        })
    }

    /// A valid refresh token, as if the user had signed in in an earlier run.
    fn existing_session(&self) -> String {
        self.issue()["refresh_token"].as_str().unwrap().to_string()
    }

    fn expire_access_tokens(&self) {
        self.lock().valid_access.clear();
    }

    fn force(&self, path: &str, status: u16, headers: Vec<(&'static str, String)>, body: Value) {
        self.lock()
            .forced
            .insert(path.to_string(), (status, headers, body.to_string()));
    }

    fn refresh_calls(&self) -> u32 {
        self.lock().refresh_calls
    }
}

fn user() -> Value {
    json!({ "id": USER_ID, "email": "ada@gmail.com", "name": "Ada", "workspace_id": WORKSPACE_ID,
            "created_at": 1731340800000i64 })
}

fn error(status: u16, code: &str) -> Response {
    (
        StatusCode::from_u16(status).unwrap(),
        Json(json!({ "error": { "code": code, "message": "A readable sentence." } })),
    )
        .into_response()
}

fn authorized(m: &Mock, headers: &HeaderMap) -> Result<String, Response> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_string();
    if m.lock().valid_access.contains(&token) {
        Ok(token)
    } else {
        Err(error(401, "unauthorized"))
    }
}

async fn record(State(m): State<Mock>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let entry = {
        let header = |name: &str| {
            req.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        (
            format!("{} {path}", req.method()),
            header("workdesk-protocol"),
            header("user-agent"),
        )
    };
    let forced = {
        let mut i = m.lock();
        i.requests.push(entry);
        i.forced.get(&path).cloned()
    };
    if let Some((status, headers, body)) = forced {
        let mut resp = (StatusCode::from_u16(status).unwrap(), body).into_response();
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
        for (k, v) in headers {
            resp.headers_mut().insert(k, v.parse().unwrap());
        }
        return resp;
    }
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(
        "workdesk-protocol",
        header::HeaderValue::from(PROTOCOL_VERSION),
    );
    resp
}

async fn providers() -> Json<Value> {
    Json(json!({ "providers": ["google"] }))
}

async fn refresh(State(m): State<Mock>, Json(body): Json<Value>) -> Response {
    let delay = {
        let mut i = m.lock();
        i.refresh_calls += 1;
        i.refresh_delay
    };
    tokio::time::sleep(delay).await;
    let token = body["refresh_token"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let mut i = m.lock();
    if i.current_refresh.as_deref() == Some(token.as_str()) {
        let session = i.session_of.get(&token).copied();
        i.rotated.insert(token);
        drop(i);
        Json(m.issue_in(session)).into_response()
    } else if i.rotated.contains(&token) {
        i.current_refresh = None;
        error(401, "token_reused")
    } else {
        error(401, "invalid_token")
    }
}

async fn me(State(m): State<Mock>, headers: HeaderMap) -> Response {
    match authorized(&m, &headers) {
        Ok(_) => Json(json!({ "user": user() })).into_response(),
        Err(r) => r,
    }
}

/// Revokes the session of the access token: its access tokens, and its refresh token when that is the current one.
async fn logout(State(m): State<Mock>, headers: HeaderMap) -> Response {
    let gate = m.lock().logout_gate.clone();
    if let Some(gate) = gate {
        gate.notified().await;
    }
    match authorized(&m, &headers) {
        Ok(token) => {
            let mut guard = m.lock();
            let i = &mut *guard;
            i.logouts += 1;
            let session = i.session_of.get(&token).copied();
            i.valid_access
                .retain(|t| i.session_of.get(t).copied() != session);
            if i.current_refresh
                .as_ref()
                .is_some_and(|r| i.session_of.get(r).copied() == session)
            {
                i.current_refresh = None;
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(r) => r,
    }
}

async fn push(State(m): State<Mock>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(r) = authorized(&m, &headers) {
        return r;
    }
    let accepted: Vec<Value> = body["records"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(n, r)| json!({ "entity": r["entity"], "id": r["id"], "server_seq": 100 + n }))
        .collect();
    m.lock().pushes.push(body);
    Json(json!({ "accepted": accepted, "rejected": [] })).into_response()
}

async fn pull(
    State(m): State<Mock>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let delay = m.lock().pull_delay;
    tokio::time::sleep(delay).await;
    if let Err(r) = authorized(&m, &headers) {
        return r;
    }
    let since: i64 = q.get("since").and_then(|s| s.parse().ok()).unwrap_or(0);
    m.lock().pulls.push(q);
    let mut rec = record_json("pulled");
    rec["server_seq"] = json!(since + 1);
    rec["updated_at"] = json!(1731340800000i64);
    Json(json!({ "records": [rec], "next_seq": since + 1, "has_more": false })).into_response()
}

async fn google_start(State(m): State<Mock>, Query(q): Query<HashMap<String, String>>) -> Response {
    let redirect_uri = q.get("redirect_uri").cloned().unwrap_or_default();
    let state = q.get("state").cloned().unwrap_or_default();
    let valid_redirect = redirect_uri.starts_with("http://127.0.0.1:")
        && redirect_uri.ends_with("/callback")
        && !redirect_uri.contains('?');
    let valid_state =
        (8..=128).contains(&state.len()) && state.bytes().all(|b| unreserved(b as char));
    if !valid_redirect
        || !valid_state
        || q.get("code_challenge_method").map(String::as_str) != Some("S256")
        || q.get("code_challenge").map(String::len) != Some(43)
    {
        return (StatusCode::BAD_REQUEST, "invalid sign-in request").into_response();
    }
    let error = {
        let mut i = m.lock();
        i.challenge = q.get("code_challenge").cloned();
        i.google_error.clone()
    };
    let target = match error {
        Some(e) => format!("{redirect_uri}?error={e}&state={state}"),
        None => format!("{redirect_uri}?code={GOOGLE_CODE}&state={state}"),
    };
    (StatusCode::FOUND, [(header::LOCATION, target)]).into_response()
}

fn unreserved(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-._~".contains(c)
}

fn pkce(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier))
}

async fn google_exchange(State(m): State<Mock>, Json(body): Json<Value>) -> Response {
    let verifier = body["code_verifier"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let ok = {
        let mut i = m.lock();
        i.exchanges.push(body.clone());
        let ok = body["code"] == GOOGLE_CODE
            && (43..=128).contains(&verifier.len())
            && verifier.chars().all(unreserved)
            && i.challenge.as_deref() == Some(pkce(&verifier).as_str());
        i.challenge = None;
        ok
    };
    if ok {
        Json(m.issue()).into_response()
    } else {
        error(401, "invalid_token")
    }
}

async fn healthz() -> Json<Value> {
    Json(json!({ "status": "ok", "protocol": 1 }))
}

async fn spawn_mock(m: &Mock) -> String {
    let app = Router::new()
        .route("/v1/auth/providers", get(providers))
        .route("/v1/auth/refresh", post(refresh))
        .route("/v1/auth/me", get(me))
        .route("/v1/auth/logout", post(logout))
        .route("/v1/auth/google/start", get(google_start))
        .route("/v1/auth/google/exchange", post(google_exchange))
        .route("/v1/sync/push", post(push))
        .route("/v1/sync/pull", get(pull))
        .route("/healthz", get(healthz))
        .layer(middleware::from_fn_with_state(m.clone(), record))
        .with_state(m.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// An address where nothing listens.
fn dead_server() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    format!("http://127.0.0.1:{port}")
}

fn options() -> ClientOptions {
    ClientOptions {
        connect_timeout: Duration::from_secs(2),
        timeout: Duration::from_secs(5),
        probe_timeout: Duration::from_secs(2),
        logout_timeout: Duration::from_secs(2),
    }
}

fn client(url: &str, creds: &Arc<MemoryCredentialStore>) -> Arc<ApiClient> {
    Arc::new(ApiClient::with_options(url, creds.clone(), options()).unwrap())
}

/// A mock server and a client that is signed in from an "earlier run" (refresh token in the store).
async fn signed_in() -> (Mock, String, Arc<MemoryCredentialStore>, Arc<ApiClient>) {
    let m = Mock::default();
    let url = spawn_mock(&m).await;
    let creds = Arc::new(MemoryCredentialStore::new());
    creds.set(&url, &m.existing_session()).unwrap();
    let c = client(&url, &creds);
    (m, url, creds, c)
}

fn record_json(id: &str) -> Value {
    json!({
        "entity": "board_tasks", "id": id, "workspace_id": WORKSPACE_ID,
        "data": { "title": "T" }, "version": 1, "hlc": "001731340800000-00000",
        "deleted": false, "device_id": "dev"
    })
}

fn sync_record(id: &str) -> SyncRecord {
    serde_json::from_value(record_json(id)).unwrap()
}

/// The fake browser: follows the server's redirect to the loopback listener like a real one.
fn browser() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().no_proxy().build().unwrap()
}

/// `open_browser` for the sign-in: visits the URL in the fake browser and reports the page it ended on.
fn visit(page: oneshot::Sender<(u16, String)>) -> impl FnOnce(&str) -> Result<(), String> + Send {
    move |url: &str| {
        let url = url.to_string();
        tokio::spawn(async move {
            let resp = browser().get(url).send().await.unwrap();
            let status = resp.status().as_u16();
            let _ = page.send((status, resp.text().await.unwrap()));
        });
        Ok(())
    }
}

fn redirect_uri(start_url: &str) -> String {
    url::Url::parse(start_url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "redirect_uri")
        .unwrap()
        .1
        .into_owned()
}

// ---------------------------------------------------------------------------------------------------- tests

#[tokio::test(flavor = "multi_thread")]
async fn every_request_carries_the_protocol_version() {
    let (m, _url, _creds, c) = signed_in().await;
    assert_eq!(c.providers().await.unwrap(), vec!["google".to_string()]);
    assert_eq!(c.me().await.unwrap().workspace_id, WORKSPACE_ID);
    c.push_records(&[sync_record("t1")]).await.unwrap();
    c.pull_records(0, 500).await.unwrap();
    c.probe().await.unwrap();
    c.logout().await.unwrap();
    let requests = m.lock().requests.clone();
    let v1: Vec<_> = requests.iter().filter(|r| r.0.contains(" /v1/")).collect();
    assert!(v1.len() >= 6, "{requests:?}");
    for (what, protocol, agent) in &requests {
        assert_eq!(
            protocol.as_deref(),
            Some(PROTOCOL_VERSION.to_string().as_str()),
            "{what}"
        );
        assert!(
            agent
                .as_deref()
                .unwrap_or_default()
                .starts_with("Workdesk/"),
            "{what}: {agent:?}"
        );
    }
    assert!(requests.iter().any(|r| r.0 == "HEAD /healthz"));
}

#[tokio::test(flavor = "multi_thread")]
async fn error_answers_become_typed_errors() {
    let (m, _url, _creds, c) = signed_in().await;
    m.force(
        "/v1/sync/push",
        400,
        vec![],
        json!({ "error": { "code": "validation", "message": "records[0].hlc is not a valid HLC.",
                           "fields": { "records[0].hlc": "bad format" } } }),
    );
    let e = c.push_records(&[sync_record("t")]).await.unwrap_err();
    assert_eq!(e.to_string(), "records[0].hlc is not a valid HLC.");
    assert_eq!(e.fields().unwrap()["records[0].hlc"], "bad format");
    assert!(matches!(
        SyncTransport::push(c.as_ref(), &[sync_record("t")]).await,
        Err(TransportError::Server { status: 400, ref code, .. }) if code == "validation"
    ));

    let unsupported = json!({ "error": { "code": "unsupported_protocol", "message": "Update Workdesk to keep syncing." } });
    m.force("/v1/sync/push", 426, vec![], unsupported.clone());
    assert_eq!(
        c.push_records(&[sync_record("t")]).await.unwrap_err(),
        ApiError::UnsupportedProtocol
    );
    assert_eq!(
        SyncTransport::push(c.as_ref(), &[sync_record("t")])
            .await
            .unwrap_err(),
        TransportError::UnsupportedProtocol
    );
    m.force("/v1/auth/providers", 426, vec![], unsupported);
    assert_eq!(
        c.providers().await.unwrap_err(),
        ApiError::UnsupportedProtocol
    );

    m.force(
        "/v1/sync/pull",
        429,
        vec![("retry-after", "17".into())],
        json!({ "error": { "code": "rate_limited", "message": "Slow down." } }),
    );
    let e = c.pull_records(0, 500).await.unwrap_err();
    assert_eq!(e.retry_after(), Some(17));
    m.force(
        "/v1/sync/pull",
        500,
        vec![],
        json!({ "error": { "code": "internal", "message": "Something went wrong." } }),
    );
    assert_eq!(
        SyncTransport::pull(c.as_ref(), None, 0, 500)
            .await
            .unwrap_err(),
        TransportError::Server {
            status: 500,
            code: "internal".into(),
            message: "Something went wrong.".into()
        }
    );
    m.force(
        "/v1/sync/pull",
        502,
        vec![],
        json!("<html>bad gateway</html>"),
    );
    assert!(matches!(
        c.pull_records(0, 500).await.unwrap_err(),
        ApiError::Server { status: 502, .. }
    ));
    m.force(
        "/v1/sync/pull",
        413,
        vec![],
        json!({ "error": { "code": "payload_too_large", "message": "Too big." } }),
    );
    assert_eq!(
        c.pull_records(0, 500).await.unwrap_err(),
        ApiError::PayloadTooLarge
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_session_is_signed_in_and_refreshes_lazily() {
    let m = Mock::default();
    let url = spawn_mock(&m).await;
    let creds = Arc::new(MemoryCredentialStore::new());
    let first = m.existing_session();
    creds.set(&format!("{url}/"), "ignored").unwrap();
    creds.set(&url, &first).unwrap();
    let c = client(&format!("{url}/"), &creds);
    assert_eq!(c.credential_key(), url);
    assert_eq!(c.auth_state(), AuthState::SignedIn);
    assert_eq!(m.refresh_calls(), 0, "nothing happens until the first call");
    c.me().await.unwrap();
    assert_eq!(m.refresh_calls(), 1);
    c.me().await.unwrap();
    assert_eq!(m.refresh_calls(), 1, "the access token is reused");

    // The rotated refresh token was persisted; the old one is now "reused".
    let second = creds.get(&url).unwrap().unwrap();
    assert_ne!(second, first);
    assert_eq!(m.lock().current_refresh.as_deref(), Some(second.as_str()));
    // A new client (the app restarted) continues with the stored token.
    let restarted = client(&url, &creds);
    restarted.me().await.unwrap();
    assert_eq!(m.refresh_calls(), 2);
    assert_ne!(creds.get(&url).unwrap().unwrap(), second);
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_401s_share_one_refresh() {
    let (m, url, creds, c) = signed_in().await;
    c.me().await.unwrap();
    assert_eq!(m.refresh_calls(), 1);
    let before = creds.get(&url).unwrap().unwrap();

    // The server forgets every access token; ten pulls run at once and all get 401.
    m.expire_access_tokens();
    {
        let mut i = m.lock();
        i.pull_delay = Duration::from_millis(100);
        i.refresh_delay = Duration::from_millis(200);
    }
    let mut tasks = tokio::task::JoinSet::new();
    for n in 0..10 {
        let c = c.clone();
        tasks.spawn(async move { c.pull_records(n, 500).await });
    }
    while let Some(r) = tasks.join_next().await {
        r.unwrap().unwrap();
    }
    assert_eq!(m.refresh_calls(), 2, "one refresh for all ten 401s");
    assert_eq!(m.lock().pulls.len(), 10);
    let after = creds.get(&url).unwrap().unwrap();
    assert_ne!(after, before, "the rotated refresh token is stored");
    assert_eq!(c.auth_state(), AuthState::SignedIn);
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_first_calls_share_one_refresh() {
    let (m, _url, _creds, c) = signed_in().await;
    m.lock().refresh_delay = Duration::from_millis(200);
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let c = c.clone();
        tasks.spawn(async move { c.me().await });
    }
    while let Some(r) = tasks.join_next().await {
        r.unwrap().unwrap();
    }
    assert_eq!(m.refresh_calls(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_refresh_signs_out() {
    // Unknown refresh token.
    let m = Mock::default();
    let url = spawn_mock(&m).await;
    let creds = Arc::new(MemoryCredentialStore::new());
    creds.set(&url, "refresh-unknown-SECRET").unwrap();
    let c = client(&url, &creds);
    let mut auth = c.subscribe_auth();
    assert_eq!(*auth.borrow_and_update(), AuthState::SignedIn);
    let e = c.me().await.unwrap_err();
    assert_eq!(
        e,
        ApiError::SignedOut {
            reason: "invalid_token".into()
        }
    );
    assert!(e.is_signed_out());
    assert!(!e.to_string().contains("SECRET"));
    assert_eq!(creds.get(&url).unwrap(), None, "credentials deleted");
    assert_eq!(c.auth_state(), AuthState::Expired);
    assert!(auth.has_changed().unwrap());
    assert_eq!(*auth.borrow_and_update(), AuthState::Expired);
    // Later calls fail without asking the server again.
    let calls = m.refresh_calls();
    assert!(c.me().await.unwrap_err().is_signed_out());
    assert_eq!(
        SyncTransport::pull(c.as_ref(), None, 0, 500)
            .await
            .unwrap_err(),
        TransportError::SignedOut
    );
    assert_eq!(m.refresh_calls(), calls);

    // A reused (already rotated) refresh token: the server ends the session.
    let (m, url, creds, c) = signed_in().await;
    let stale = creds.get(&url).unwrap().unwrap();
    c.me().await.unwrap();
    let other_store = Arc::new(MemoryCredentialStore::new());
    other_store.set(&url, &stale).unwrap();
    let thief = client(&url, &other_store);
    assert_eq!(
        thief.me().await.unwrap_err(),
        ApiError::SignedOut {
            reason: "token_reused".into()
        }
    );
    // The session is revoked server-side: the real client is signed out at its next refresh.
    m.expire_access_tokens();
    assert_eq!(
        SyncTransport::push(c.as_ref(), &[sync_record("t")])
            .await
            .unwrap_err(),
        TransportError::SignedOut
    );
    assert_eq!(creds.get(&url).unwrap(), None);
    assert_eq!(c.auth_state(), AuthState::Expired);
}

#[tokio::test(flavor = "multi_thread")]
async fn logout_ends_the_session_and_works_offline() {
    let (m, url, creds, c) = signed_in().await;
    c.me().await.unwrap();
    let mut auth = c.subscribe_auth();
    c.logout().await.unwrap();
    assert_eq!(m.lock().logouts, 1);
    assert_eq!(creds.get(&url).unwrap(), None);
    assert_eq!(c.auth_state(), AuthState::SignedOut);
    assert_eq!(*auth.borrow_and_update(), AuthState::SignedOut);
    assert_eq!(c.me().await.unwrap_err(), ApiError::NotSignedIn);

    // Offline: the server can't be reached, the local credentials go anyway.
    let url = dead_server();
    let creds = Arc::new(MemoryCredentialStore::new());
    creds.set(&url, "refresh-offline-SECRET").unwrap();
    let c = client(&url, &creds);
    assert_eq!(c.auth_state(), AuthState::SignedIn);
    let started = Instant::now();
    c.logout().await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(creds.get(&url).unwrap(), None);
    assert_eq!(c.auth_state(), AuthState::SignedOut);
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_errors_and_probe() {
    let url = dead_server();
    let creds = Arc::new(MemoryCredentialStore::new());
    creds.set(&url, "refresh-SECRET").unwrap();
    let c = client(&url, &creds);
    let e = c.providers().await.unwrap_err();
    assert!(e.is_offline(), "{e:?}");
    assert!(c.probe().await.unwrap_err().is_offline());
    match SyncTransport::pull(c.as_ref(), None, 0, 500).await {
        Err(TransportError::Offline(msg)) => assert!(!msg.contains("SECRET"), "{msg}"),
        other => panic!("expected offline, got {other:?}"),
    }
    assert_eq!(
        creds.get(&url).unwrap().as_deref(),
        Some("refresh-SECRET"),
        "offline is not a sign-out"
    );
    assert_eq!(c.auth_state(), AuthState::SignedIn);

    let (_m, _url, _creds, live) = signed_in().await;
    live.probe().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_transport_push_and_pull() {
    let (m, _url, _creds, c) = signed_in().await;
    let transport: Arc<dyn SyncTransport> = c.clone();
    let records = vec![sync_record("a"), sync_record("b")];
    let pushed = transport.push(&records).await.unwrap();
    assert_eq!(pushed.accepted.len(), 2);
    assert_eq!(pushed.accepted[1].id, "b");
    assert_eq!(pushed.accepted[1].server_seq, 101);
    let sent = m.lock().pushes[0].clone();
    assert_eq!(sent["records"][0]["entity"], "board_tasks");
    assert!(
        sent["records"][0].get("server_seq").is_none(),
        "clients don't send server fields"
    );

    let pulled = transport.pull(None, 41, 200).await.unwrap();
    assert_eq!(pulled.next_seq, 42);
    assert!(!pulled.has_more);
    assert_eq!(pulled.records[0].server_seq, Some(42));
    let q = m.lock().pulls[0].clone();
    assert_eq!(q["since"], "41");
    assert_eq!(q["limit"], "200");

    // A 401 is retried once after a refresh.
    m.expire_access_tokens();
    let calls = m.refresh_calls();
    transport.pull(None, 0, 500).await.unwrap();
    assert_eq!(m.refresh_calls(), calls + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn google_sign_in_end_to_end() {
    let m = Mock::default();
    let url = spawn_mock(&m).await;
    let creds = Arc::new(MemoryCredentialStore::new());
    let c = client(&url, &creds);
    let mut auth = c.subscribe_auth();
    assert_eq!(c.auth_state(), AuthState::SignedOut);
    let (tx, rx) = oneshot::channel();
    let session = c
        .sign_in_with_google(
            visit(tx),
            "device-1",
            "Workdesk on test",
            Duration::from_secs(20),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(session.user.id, USER_ID);
    assert_eq!(session.user.workspace_id, WORKSPACE_ID);
    assert!(!session.session_id.is_empty());
    let (status, page) = rx.await.unwrap();
    assert_eq!(status, 200);
    assert!(page.contains("Signed in"), "{page}");
    assert!(page.contains("close this tab"), "{page}");

    let exchange = m.lock().exchanges[0].clone();
    assert_eq!(exchange["code"], GOOGLE_CODE);
    assert_eq!(exchange["device_id"], "device-1");
    assert_eq!(exchange["device_name"], "Workdesk on test");
    assert_eq!(exchange["code_verifier"].as_str().unwrap().len(), 64);

    assert_eq!(c.auth_state(), AuthState::SignedIn);
    assert_eq!(*auth.borrow_and_update(), AuthState::SignedIn);
    assert_eq!(
        creds.get(&url).unwrap(),
        m.lock().current_refresh,
        "refresh token stored"
    );
    c.me().await.unwrap();
    assert_eq!(
        m.refresh_calls(),
        0,
        "the access token from the exchange is used"
    );

    // Nothing secret in Debug output or messages.
    let dumps = format!("{c:?} {session:?} {creds:?} {:?}", c.auth_state());
    assert!(!dumps.contains("SECRET"), "{dumps}");
}

#[tokio::test(flavor = "multi_thread")]
async fn google_sign_in_ignores_another_state() {
    let m = Mock::default();
    let url = spawn_mock(&m).await;
    let c = client(&url, &Arc::new(MemoryCredentialStore::new()));
    let (tx, rx) = oneshot::channel();
    let open = move |start: &str| {
        let start = start.to_string();
        let callback = redirect_uri(&start);
        tokio::spawn(async move {
            // A stale tab from an earlier sign-in comes back first.
            let stale = browser()
                .get(format!(
                    "{callback}?code=stale-code-SECRET&state=someone-elses-state"
                ))
                .send()
                .await
                .unwrap();
            let stale_status = stale.status().as_u16();
            let stale_page = stale.text().await.unwrap();
            // A request for another path.
            let other = browser()
                .get(callback.replace("/callback", "/favicon.ico"))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16();
            let real = browser().get(start).send().await.unwrap();
            let _ = tx.send((stale_status, stale_page, other, real.text().await.unwrap()));
        });
        Ok(())
    };
    c.sign_in_with_google(
        open,
        "d",
        "n",
        Duration::from_secs(20),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let (stale_status, stale_page, other, real_page) = rx.await.unwrap();
    assert_eq!(stale_status, 400);
    assert!(stale_page.contains("expired"), "{stale_page}");
    assert_eq!(other, 404);
    assert!(real_page.contains("Signed in"));
    let exchanges = m.lock().exchanges.clone();
    assert_eq!(exchanges.len(), 1);
    assert_eq!(exchanges[0]["code"], GOOGLE_CODE);
}

#[tokio::test(flavor = "multi_thread")]
async fn google_refusals_are_typed() {
    for (error, expected, page_text) in [
        (
            "email_not_verified",
            ApiError::EmailNotVerified,
            "isn't verified",
        ),
        ("access_denied", ApiError::Cancelled, "Sign-in cancelled"),
        (
            "provider_error",
            ApiError::SignInFailed(String::new()),
            "not completed",
        ),
    ] {
        let m = Mock::default();
        m.lock().google_error = Some(error.into());
        let url = spawn_mock(&m).await;
        let creds = Arc::new(MemoryCredentialStore::new());
        let c = client(&url, &creds);
        let (tx, rx) = oneshot::channel();
        let e = c
            .sign_in_with_google(
                visit(tx),
                "d",
                "n",
                Duration::from_secs(20),
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert_eq!(e.code(), expected.code(), "{error}: {e:?}");
        let (_, page) = rx.await.unwrap();
        assert!(page.contains(page_text), "{error}: {page}");
        assert!(m.lock().exchanges.is_empty(), "no exchange after {error}");
        assert_eq!(c.auth_state(), AuthState::SignedOut);
        assert_eq!(creds.get(&url).unwrap(), None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn google_exchange_failures_are_reported() {
    let m = Mock::default();
    let url = spawn_mock(&m).await;
    m.force(
        "/v1/auth/google/exchange",
        401,
        vec![],
        json!({ "error": { "code": "invalid_token", "message": "The sign-in code expired." } }),
    );
    let c = client(&url, &Arc::new(MemoryCredentialStore::new()));
    let (tx, _rx) = oneshot::channel();
    let e = c
        .sign_in_with_google(
            visit(tx),
            "d",
            "n",
            Duration::from_secs(20),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(e, ApiError::InvalidToken);
    assert_eq!(c.auth_state(), AuthState::SignedOut);

    // The browser can't be opened.
    let e = c
        .sign_in_with_google(
            |_: &str| Err("no browser installed".to_string()),
            "d",
            "n",
            Duration::from_secs(20),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code(), "sign_in_failed");
    assert!(e.to_string().contains("no browser installed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn google_sign_in_can_be_cancelled_and_times_out() {
    let m = Mock::default();
    let url = spawn_mock(&m).await;
    let c = client(&url, &Arc::new(MemoryCredentialStore::new()));

    let cancel = CancellationToken::new();
    let (port_tx, port_rx) = std::sync::mpsc::channel();
    let canceller = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        canceller.cancel();
    });
    let started = Instant::now();
    let e = c
        .sign_in_with_google(
            move |start: &str| {
                port_tx.send(redirect_uri(start)).unwrap();
                Ok(())
            },
            "d",
            "n",
            Duration::from_secs(60),
            &cancel,
        )
        .await
        .unwrap_err();
    assert_eq!(e, ApiError::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(5));
    // The loopback listener is closed once the sign-in is over.
    let callback = port_rx.recv().unwrap();
    let addr = url::Url::parse(&callback).unwrap();
    let port = addr.port().unwrap();
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());

    let started = Instant::now();
    let e = c
        .sign_in_with_google(
            |_: &str| Ok(()),
            "d",
            "n",
            Duration::from_millis(200),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(e, ApiError::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(m.lock().exchanges.is_empty());
    assert_eq!(c.auth_state(), AuthState::SignedOut);
}

#[tokio::test(flavor = "multi_thread")]
async fn tokens_never_show_in_debug_or_errors() {
    let (m, url, creds, c) = signed_in().await;
    c.me().await.unwrap();
    // A garbled success answer that quotes a token must not end up in the error message.
    m.force(
        "/v1/auth/me",
        200,
        vec![],
        json!({ "user": "access-1-SECRET", "access_token": 5 }),
    );
    let e = c.me().await.unwrap_err();
    assert_eq!(e.code(), "decode");
    m.force(
        "/v1/auth/refresh",
        200,
        vec![],
        json!({ "user": user(), "access_token": "access-9-SECRET", "refresh_token": ["refresh-9-SECRET"] }),
    );
    m.expire_access_tokens();
    let e2 = c.pull_records(0, 1).await.unwrap_err();
    assert_eq!(e2.code(), "decode");
    let tokens: workdesk_core::account::Tokens = serde_json::from_value(m.issue()).unwrap();
    let dumps = format!(
        "{c:?} {c:#?} {creds:?} {e:?} {e} {e2:?} {e2} {tokens:?} {tokens:#?} {:?}",
        TransportError::from(e2.clone())
    );
    assert!(!dumps.contains("SECRET"), "{dumps}");
    assert!(creds.get(&url).unwrap().unwrap().contains("SECRET"));
}

// ------------------------------------------------------------------------- shared keychain, sign-out

/// Waits (up to 10 s) until `f` is true.
async fn eventually(mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    f()
}

#[tokio::test(flavor = "multi_thread")]
async fn two_clients_sharing_the_keychain_never_sign_each_other_out() {
    // Two app instances on one computer: one credential store (the keychain), one session.
    let (m, url, creds, first) = signed_in().await;
    let second = client(&url, &creds);
    second.me().await.unwrap();
    first.me().await.unwrap();
    assert_eq!(m.refresh_calls(), 2);
    // The first one's refresh rotated the token the second one still remembers; the second one refreshes next.
    for round in 0..3 {
        m.expire_access_tokens();
        second
            .me()
            .await
            .unwrap_or_else(|e| panic!("round {round}: {e:?}"));
        first
            .pull_records(0, 1)
            .await
            .unwrap_or_else(|e| panic!("round {round}: {e:?}"));
    }
    assert_eq!(m.refresh_calls(), 8);
    for c in [&first, &second] {
        assert_eq!(c.auth_state(), AuthState::SignedIn);
    }
    let current = m.lock().current_refresh.clone();
    assert!(current.is_some(), "the session is alive on the server");
    assert_eq!(
        creds.get(&url).unwrap(),
        current,
        "the latest token is stored"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_refresh_is_retried_once_with_a_newer_stored_token() {
    let (m, url, creds, c) = signed_in().await;
    c.me().await.unwrap();
    m.expire_access_tokens();
    m.lock().refresh_delay = Duration::from_millis(300);
    let call = tokio::spawn({
        let c = c.clone();
        async move { c.me().await }
    });
    // While that refresh is on its way, another instance sharing the keychain signs in again: a new session,
    // whose token replaces the presented one in the store (the server no longer accepts the presented one).
    assert!(eventually(|| m.refresh_calls() == 2).await);
    let other = m.issue();
    m.lock().refresh_delay = Duration::ZERO;
    creds
        .set(&url, other["refresh_token"].as_str().unwrap())
        .unwrap();
    call.await.unwrap().unwrap();
    assert_eq!(
        m.refresh_calls(),
        3,
        "refused once, then retried with the stored token"
    );
    assert_eq!(c.auth_state(), AuthState::SignedIn);
    assert_eq!(creds.get(&url).unwrap(), m.lock().current_refresh);

    // Refused with nothing newer in the store: signed out, and the store entry (the token it presented) is deleted.
    m.lock().current_refresh = None;
    m.expire_access_tokens();
    assert!(c.me().await.unwrap_err().is_signed_out());
    assert_eq!(m.refresh_calls(), 4, "no retry with the same token");
    assert_eq!(c.auth_state(), AuthState::Expired);
    assert_eq!(creds.get(&url).unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_accounts_sign_in_in_the_store_is_never_adopted() {
    let (m, url, creds, c) = signed_in().await;
    c.me().await.unwrap();
    // Another instance sharing the keychain signed out and signed in with another account.
    m.lock().next_user = Some(json!({
        "id": "0190a2b4-5c6d-7e8f-9a0b-0000000000bb", "email": "ben@gmail.com", "name": "Ben",
        "workspace_id": "0190a2b4-5c6d-7e8f-9a0b-0000000000b1", "created_at": 1
    }));
    let ben = m.issue();
    creds
        .set(&url, ben["refresh_token"].as_str().unwrap())
        .unwrap();
    m.expire_access_tokens();
    assert_eq!(
        c.me().await.unwrap_err(),
        ApiError::SignedOut {
            reason: "another_account".into()
        }
    );
    assert_eq!(c.auth_state(), AuthState::Expired);
    // The other instance's session goes on: its rotated token was stored, not deleted.
    let stored = creds.get(&url).unwrap();
    assert!(stored.is_some());
    assert_eq!(stored, m.lock().current_refresh);
    let bens_instance = client(&url, &creds);
    bens_instance.me().await.unwrap();
    // A later call of the expired client still refuses it.
    assert!(c.me().await.unwrap_err().is_signed_out());
    assert_eq!(creds.get(&url).unwrap(), m.lock().current_refresh);
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_is_immediate_and_the_session_is_revoked_in_the_background() {
    let (m, url, creds, c) = signed_in().await;
    c.me().await.unwrap();
    let old_refresh = creds.get(&url).unwrap().unwrap();
    let mut auth = c.subscribe_auth();
    let revoke = c.sign_out_detached();
    // Signed out here before anything was sent.
    assert_eq!(c.auth_state(), AuthState::SignedOut);
    assert_eq!(*auth.borrow_and_update(), AuthState::SignedOut);
    assert_eq!(creds.get(&url).unwrap(), None);
    assert_eq!(m.lock().logouts, 0);
    assert_eq!(c.me().await.unwrap_err(), ApiError::NotSignedIn);
    revoke.await;
    assert_eq!(m.lock().logouts, 1);
    assert_eq!(m.lock().current_refresh, None, "revoked on the server");
    let elsewhere = Arc::new(MemoryCredentialStore::new());
    elsewhere.set(&url, &old_refresh).unwrap();
    assert!(client(&url, &elsewhere)
        .me()
        .await
        .unwrap_err()
        .is_signed_out());

    // The access token is refused: one refresh with the captured refresh token, then the logout.
    let (m, url, creds, c) = signed_in().await;
    c.me().await.unwrap();
    m.expire_access_tokens();
    c.sign_out_detached().await;
    assert_eq!((m.refresh_calls(), m.lock().logouts), (2, 1));
    assert_eq!(m.lock().current_refresh, None);
    assert_eq!(creds.get(&url).unwrap(), None, "nothing written back");
    assert_eq!(c.auth_state(), AuthState::SignedOut);

    // No access token yet (started from the stored sign-in): the same.
    let (m, url, creds, c) = signed_in().await;
    c.sign_out_detached().await;
    assert_eq!((m.refresh_calls(), m.lock().logouts), (1, 1));
    assert_eq!(m.lock().current_refresh, None);
    assert_eq!(creds.get(&url).unwrap(), None);

    // A server that accepts connections and never answers: the revocation gives up after `logout_timeout`.
    let hanging = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", hanging.local_addr().unwrap());
    let held = tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((socket, _)) = hanging.accept().await {
            open.push(socket);
        }
    });
    let creds = Arc::new(MemoryCredentialStore::new());
    creds.set(&url, "refresh-hanging-SECRET").unwrap();
    let options = ClientOptions {
        logout_timeout: Duration::from_millis(300),
        ..options()
    };
    let c = ApiClient::with_options(&url, creds.clone(), options).unwrap();
    let started = Instant::now();
    let revoke = c.sign_out_detached();
    assert!(started.elapsed() < Duration::from_millis(200));
    assert_eq!(creds.get(&url).unwrap(), None);
    assert_eq!(c.auth_state(), AuthState::SignedOut);
    revoke.await;
    assert!(started.elapsed() < Duration::from_secs(2));
    held.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_while_the_revocation_is_pending_keeps_its_session() {
    let (m, url, creds, c) = signed_in().await;
    c.me().await.unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    m.lock().logout_gate = Some(gate.clone());
    let revoke = tokio::spawn(c.sign_out_detached());
    assert!(
        eventually(|| m
            .lock()
            .requests
            .iter()
            .any(|r| r.0 == "POST /v1/auth/logout"))
        .await
    );
    // The user signs in again while the old session's logout waits on the server.
    let (tx, _rx) = oneshot::channel();
    c.sign_in_with_google(
        visit(tx),
        "d",
        "n",
        Duration::from_secs(20),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let fresh = creds.get(&url).unwrap().expect("the new sign-in is stored");
    gate.notify_one();
    revoke.await.unwrap();
    assert_eq!(m.lock().logouts, 1);
    assert_eq!(c.auth_state(), AuthState::SignedIn);
    assert_eq!(creds.get(&url).unwrap().as_deref(), Some(fresh.as_str()));
    // The new session works, also after a refresh.
    c.me().await.unwrap();
    m.expire_access_tokens();
    c.me().await.unwrap();
    assert_eq!(c.auth_state(), AuthState::SignedIn);
}
