//! Shared helpers: an in-process server on a fresh database with the fake Google, a small JSON client and a fake
//! browser for the sign-in flow.

#![allow(dead_code)]

use reqwest::header::{HeaderMap, LOCATION};
use reqwest::{redirect, Client, Method, StatusCode};
use serde_json::{json, Value};
use url::Url;
use uuid::Uuid;
use workdesk_server::mail::Outbox;
use workdesk_server::oauth::pkce_challenge;
use workdesk_server::test_support::{
    spawn_with, spawn_with_mail, test_database, FakeGoogle, TestServer,
};
use workdesk_server::{Config, PROTOCOL_VERSION};

/// The app's PKCE verifier / redirect URI / state in the tests (nothing listens on the redirect URI: the fake
/// browser stops at the redirect to it).
pub const VERIFIER: &str = "app-verifier-0123456789-0123456789-0123456789";
pub const APP_REDIRECT: &str = "http://127.0.0.1:9/callback";
pub const APP_STATE: &str = "app-state-123";

/// The server's current protocol version as a header value: what an up-to-date client sends and what every response
/// carries.
pub fn current_protocol() -> String {
    PROTOCOL_VERSION.to_string()
}

pub struct Api {
    pub server: TestServer,
    pub google: Option<FakeGoogle>,
    /// Never follows redirects.
    pub http: Client,
}

#[derive(Debug)]
pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
    pub text: String,
}

impl Resp {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub access: String,
    pub refresh: String,
    pub session_id: String,
    pub user: Value,
}

impl Session {
    pub fn from_tokens(body: &Value) -> Self {
        Session {
            access: body["access_token"]
                .as_str()
                .expect("access_token")
                .to_string(),
            refresh: body["refresh_token"]
                .as_str()
                .expect("refresh_token")
                .to_string(),
            session_id: body["session_id"].as_str().expect("session_id").to_string(),
            user: body["user"].clone(),
        }
    }

    pub fn user_id(&self) -> Uuid {
        Uuid::parse_str(self.user["id"].as_str().expect("user.id")).expect("uuid")
    }

    pub fn workspace_id(&self) -> String {
        self.user["workspace_id"]
            .as_str()
            .expect("user.workspace_id")
            .to_string()
    }
}

pub fn client() -> Client {
    // reqwest is built without a default TLS provider (see the crate's Cargo.toml); the server installs ring too.
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder()
        .no_proxy()
        .redirect(redirect::Policy::none())
        .build()
        .expect("http client")
}

/// A server with Google sign-in (the fake); `None` (test skipped) without PostgreSQL.
pub async fn setup() -> Option<Api> {
    setup_with(|_| {}).await
}

/// Like [`setup`], with changes to the server's configuration.
pub async fn setup_with(configure: impl FnOnce(&mut Config)) -> Option<Api> {
    let database_url = test_database().await?;
    Some(setup_on(&database_url, configure).await)
}

/// A server with Google sign-in (the fake) on an existing database (migrated by the server at start).
pub async fn setup_on(database_url: &str, configure: impl FnOnce(&mut Config)) -> Api {
    let google = FakeGoogle::start().await;
    let google_config = google.config();
    let server = spawn_with(database_url, move |c| {
        c.google = Some(google_config);
        configure(c);
    })
    .await;
    Api {
        server,
        google: Some(google),
        http: client(),
    }
}

/// A server without Google.
/// Like [`setup`], with invitation emails captured in the returned outbox.
pub async fn setup_with_mail() -> Option<(Api, Outbox)> {
    let database_url = test_database().await?;
    let google = FakeGoogle::start().await;
    let google_config = google.config();
    let (server, outbox) = spawn_with_mail(&database_url, move |c| {
        c.google = Some(google_config);
    })
    .await;
    let api = Api {
        server,
        google: Some(google),
        http: client(),
    };
    Some((api, outbox))
}

pub async fn setup_without_google() -> Option<Api> {
    let database_url = test_database().await?;
    let server = spawn_with(&database_url, |_| {}).await;
    Some(Api {
        server,
        google: None,
        http: client(),
    })
}

pub fn location(headers: &HeaderMap) -> Url {
    let loc = headers
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .expect("Location header");
    Url::parse(loc).expect("Location URL")
}

pub fn param(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

impl Api {
    pub fn google(&self) -> &FakeGoogle {
        self.google.as_ref().expect("this server has Google")
    }

    /// Sends a request with `Workdesk-Protocol: <current version>`, unless `headers` sets that header (an empty value
    /// omits it).
    pub async fn request(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Resp {
        let mut req = self.http.request(method, self.server.url(path));
        if !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("workdesk-protocol"))
        {
            req = req.header("workdesk-protocol", current_protocol());
        }
        if let Some(token) = token {
            req = req.bearer_auth(token);
        }
        if let Some(body) = body {
            req = req.json(&body);
        }
        for (k, v) in headers {
            if !v.is_empty() {
                req = req.header(*k, *v);
            }
        }
        let resp = req.send().await.expect("send request");
        let status = resp.status();
        let headers = resp.headers().clone();
        let text = resp.text().await.expect("read body");
        let body = serde_json::from_str(&text).unwrap_or(Value::Null);
        Resp {
            status,
            headers,
            body,
            text,
        }
    }

    pub async fn post(&self, path: &str, body: Value) -> Resp {
        self.request(Method::POST, path, None, Some(body), &[])
            .await
    }

    pub async fn post_auth(&self, path: &str, token: &str, body: Option<Value>) -> Resp {
        self.request(Method::POST, path, Some(token), body, &[])
            .await
    }

    pub async fn get(&self, path: &str) -> Resp {
        self.request(Method::GET, path, None, None, &[]).await
    }

    pub async fn get_auth(&self, path: &str, token: &str) -> Resp {
        self.request(Method::GET, path, Some(token), None, &[])
            .await
    }

    /// `GET` of an absolute URL (the browser), without following redirects.
    pub async fn browse(&self, url: &str) -> reqwest::Response {
        self.http.get(url).send().await.expect("browser request")
    }

    /// The start URL with the test's redirect URI, state and challenge.
    pub fn start_url(&self) -> String {
        self.start_url_with(&[
            ("redirect_uri", APP_REDIRECT),
            ("state", APP_STATE),
            ("code_challenge", &pkce_challenge(VERIFIER)),
            ("code_challenge_method", "S256"),
        ])
    }

    pub fn start_url_with(&self, params: &[(&str, &str)]) -> String {
        let mut url = Url::parse(&self.server.url("/v1/auth/google/start")).expect("url");
        url.query_pairs_mut().extend_pairs(params);
        url.to_string()
    }

    /// The browser part: start → fake Google → callback. Returns the server's redirect to the app.
    pub async fn browser_flow(&self) -> Url {
        let start = self.browse(&self.start_url()).await;
        assert_eq!(start.status(), StatusCode::FOUND, "start");
        let consent = self.browse(location(start.headers()).as_str()).await;
        assert_eq!(consent.status(), StatusCode::SEE_OTHER, "fake google");
        let callback = self.browse(location(consent.headers()).as_str()).await;
        assert_eq!(callback.status(), StatusCode::FOUND, "callback");
        let to_app = location(callback.headers());
        assert_eq!(
            format!(
                "{}://{}:{}{}",
                to_app.scheme(),
                to_app.host_str().unwrap_or(""),
                to_app.port().unwrap_or(0),
                to_app.path()
            ),
            APP_REDIRECT
        );
        assert_eq!(param(&to_app, "state").as_deref(), Some(APP_STATE));
        to_app
    }

    pub async fn exchange(&self, code: &str, verifier: &str, device_id: &str) -> Resp {
        self.post(
            "/v1/auth/google/exchange",
            json!({ "code": code, "code_verifier": verifier, "device_id": device_id,
                    "device_name": format!("Device {device_id}") }),
        )
        .await
    }

    /// A full sign-in as the fake Google's current account; returns the Tokens body.
    pub async fn sign_in_tokens(&self, device_id: &str) -> Value {
        let to_app = self.browser_flow().await;
        let code = param(&to_app, "code").unwrap_or_else(|| panic!("no code: {to_app}"));
        let resp = self.exchange(&code, VERIFIER, device_id).await;
        assert_eq!(resp.status, StatusCode::OK, "exchange: {}", resp.text);
        resp.body
    }

    /// Signs in as the Google account `(subject, email)`.
    pub async fn sign_in_as(&self, subject: &str, email: &str, device_id: &str) -> Session {
        self.google().set_user(subject, email, "Test User");
        Session::from_tokens(&self.sign_in_tokens(device_id).await)
    }

    /// Signs in as a new, unique Google account.
    pub async fn new_user(&self) -> Session {
        let id = Uuid::new_v4().simple().to_string();
        self.sign_in_as(
            &format!("sub-{id}"),
            &format!("u-{id}@example.com"),
            "dev-a",
        )
        .await
    }

    pub async fn push(&self, token: &str, records: Vec<Value>) -> Resp {
        self.post_auth("/v1/sync/push", token, Some(json!({ "records": records })))
            .await
    }

    pub async fn push_ok(&self, token: &str, records: Vec<Value>) -> Value {
        let resp = self.push(token, records).await;
        assert_eq!(resp.status, StatusCode::OK, "push: {}", resp.text);
        resp.body
    }

    pub async fn pull(&self, token: &str, since: i64, limit: Option<i64>) -> Value {
        self.pull_in(&current_protocol(), token, since, limit).await
    }

    /// A push announcing `Workdesk-Protocol: <protocol>` (`""` sends no header).
    pub async fn push_in(&self, protocol: &str, token: &str, records: Vec<Value>) -> Resp {
        self.request(
            Method::POST,
            "/v1/sync/push",
            Some(token),
            Some(json!({ "records": records })),
            &[("workdesk-protocol", protocol)],
        )
        .await
    }

    /// A successful pull announcing `Workdesk-Protocol: <protocol>` (`""` sends no header).
    pub async fn pull_in(
        &self,
        protocol: &str,
        token: &str,
        since: i64,
        limit: Option<i64>,
    ) -> Value {
        let path = match limit {
            Some(limit) => format!("/v1/sync/pull?since={since}&limit={limit}"),
            None => format!("/v1/sync/pull?since={since}"),
        };
        let resp = self
            .request(
                Method::GET,
                &path,
                Some(token),
                None,
                &[("workdesk-protocol", protocol)],
            )
            .await;
        assert_eq!(
            resp.status,
            StatusCode::OK,
            "pull in version {protocol:?}: {}",
            resp.text
        );
        assert_eq!(
            resp.header("workdesk-protocol"),
            Some(current_protocol().as_str())
        );
        resp.body
    }

    /// A pull of one workspace (`?workspace=`), in the current version; any status.
    pub async fn pull_ws_resp(
        &self,
        token: &str,
        workspace: &str,
        since: i64,
        limit: Option<i64>,
    ) -> Resp {
        let mut path = format!("/v1/sync/pull?since={since}&workspace={workspace}");
        if let Some(limit) = limit {
            path.push_str(&format!("&limit={limit}"));
        }
        self.get_auth(&path, token).await
    }

    /// A successful pull of one workspace.
    pub async fn pull_ws(
        &self,
        token: &str,
        workspace: &str,
        since: i64,
        limit: Option<i64>,
    ) -> Value {
        let resp = self.pull_ws_resp(token, workspace, since, limit).await;
        assert_eq!(
            resp.status,
            StatusCode::OK,
            "pull {workspace}: {}",
            resp.text
        );
        resp.body
    }

    pub async fn delete_auth(&self, path: &str, token: &str) -> Resp {
        self.request(Method::DELETE, path, Some(token), None, &[])
            .await
    }

    /// `POST /v1/projects {id, name}`.
    pub async fn register_project(&self, token: &str, id: &str, name: &str) -> Resp {
        self.post_auth(
            "/v1/projects",
            token,
            Some(json!({ "id": id, "name": name })),
        )
        .await
    }

    /// Registers a new project (a random id) and returns its id.
    pub async fn new_project(&self, s: &Session, name: &str) -> String {
        let id = Uuid::new_v4().to_string();
        let resp = self.register_project(&s.access, &id, name).await;
        assert_eq!(resp.status, StatusCode::CREATED, "register: {}", resp.text);
        id
    }

    /// `GET /v1/projects` (must succeed).
    pub async fn projects(&self, token: &str) -> Value {
        let resp = self.get_auth("/v1/projects", token).await;
        assert_eq!(resp.status, StatusCode::OK, "projects: {}", resp.text);
        resp.body
    }

    /// An invitation whose email (if any) is in `locale`.
    pub async fn invite_in(&self, token: &str, project: &str, email: &str, locale: &str) -> Resp {
        self.post_auth(
            &format!("/v1/projects/{project}/invites"),
            token,
            Some(json!({ "email": email, "locale": locale })),
        )
        .await
    }

    pub async fn invite(&self, token: &str, project: &str, email: &str) -> Resp {
        self.post_auth(
            &format!("/v1/projects/{project}/invites"),
            token,
            Some(json!({ "email": email })),
        )
        .await
    }

    pub async fn join(&self, token: &str, project: &str) -> Resp {
        self.post_auth(&format!("/v1/projects/{project}/join"), token, None)
            .await
    }

    /// The owner invites `member`, who joins.
    pub async fn add_member(&self, owner: &Session, project: &str, member: &Session) {
        let email = member.user["email"].as_str().expect("email").to_string();
        let invited = self.invite(&owner.access, project, &email).await;
        assert_eq!(
            invited.status,
            StatusCode::CREATED,
            "invite: {}",
            invited.text
        );
        let joined = self.join(&member.access, project).await;
        assert_eq!(joined.status, StatusCode::OK, "join: {}", joined.text);
    }

    pub async fn scalar_i64(&self, sql: &'static str, user_id: Uuid) -> i64 {
        sqlx::query_scalar(sql)
            .bind(user_id)
            .fetch_one(self.server.pool())
            .await
            .expect("scalar query")
    }
}

/// Asserts a contract error response (and the protocol header every response carries).
#[track_caller]
pub fn assert_error(resp: &Resp, status: u16, code: &str) {
    assert_eq!(
        resp.status.as_u16(),
        status,
        "unexpected status, body: {}",
        resp.text
    );
    assert_eq!(
        resp.body["error"]["code"], code,
        "unexpected code, body: {}",
        resp.text
    );
    assert!(
        resp.body["error"]["message"]
            .as_str()
            .is_some_and(|m| !m.is_empty()),
        "missing message: {}",
        resp.text
    );
    if code == "validation" {
        assert!(
            resp.body["error"]["fields"].is_object(),
            "missing fields: {}",
            resp.text
        );
    } else {
        assert!(
            resp.body["error"].get("fields").is_none(),
            "unexpected fields: {}",
            resp.text
        );
    }
    assert_eq!(
        resp.header("workdesk-protocol"),
        Some(current_protocol().as_str())
    );
}

/// Asserts a `400 validation` naming `field`.
#[track_caller]
pub fn assert_field_error(resp: &Resp, field: &str) {
    assert_error(resp, 400, "validation");
    assert!(
        resp.body["error"]["fields"][field].is_string(),
        "expected fields.{field}: {}",
        resp.text
    );
}

/// `{wall_ms:015}-{counter:05}`.
pub fn hlc(wall_ms: u64, counter: u32) -> String {
    format!("{wall_ms:015}-{counter:05}")
}

/// A record of the session's workspace.
pub fn record(
    s: &Session,
    entity: &str,
    id: &str,
    hlc: &str,
    device_id: &str,
    data: Value,
) -> Value {
    json!({
        "entity": entity,
        "id": id,
        "workspace_id": s.workspace_id(),
        "data": data,
        "version": 1,
        "hlc": hlc,
        "deleted": false,
        "device_id": device_id,
    })
}

/// A record of the workspace `workspace_id` (a project, or someone's personal workspace).
pub fn record_in(
    workspace_id: &str,
    entity: &str,
    id: &str,
    hlc: &str,
    device_id: &str,
    data: Value,
) -> Value {
    json!({
        "entity": entity,
        "id": id,
        "workspace_id": workspace_id,
        "data": data,
        "version": 1,
        "hlc": hlc,
        "deleted": false,
        "device_id": device_id,
    })
}

/// `"<hlc>/<device_id>"`.
pub fn fstamp(hlc: &str, device_id: &str) -> String {
    format!("{hlc}/{device_id}")
}

/// `record` with field stamps.
pub fn with_fields(mut record: Value, fields: Value) -> Value {
    record["fields"] = fields;
    record
}

/// The push answer's list `key` (`accepted`, `merged`, `rejected`, `refused`).
pub fn outcome<'a>(push_body: &'a Value, key: &str) -> &'a Vec<Value> {
    push_body[key]
        .as_array()
        .unwrap_or_else(|| panic!("{key}: {push_body}"))
}

/// Whether a pulled record is a member's person, which the server writes itself when the member joins (version 4).
pub fn is_member_person(record: &Value) -> bool {
    record["entity"] == "people" && record["device_id"] == "server"
}

/// The records of a pull answer, in order, without the member people (so tests about other records need not count
/// them).
pub fn records(pull: &Value) -> Vec<Value> {
    pull["records"]
        .as_array()
        .expect("records")
        .iter()
        .filter(|r| !is_member_person(r))
        .cloned()
        .collect()
}

/// The ids of a pull answer's records, in order, without the member people.
pub fn ids(pull: &Value) -> Vec<String> {
    records(pull)
        .iter()
        .map(|r| r["id"].as_str().expect("id").to_string())
        .collect()
}

pub fn seqs(push_body: &Value) -> Vec<i64> {
    push_body["accepted"]
        .as_array()
        .expect("accepted")
        .iter()
        .map(|a| a["server_seq"].as_i64().expect("server_seq"))
        .collect()
}
