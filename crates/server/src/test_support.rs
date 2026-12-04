//! Test helpers (cargo feature `test-support`): a throwaway PostgreSQL database per test, the server in-process on
//! a random port, and a fake Google. Used by this crate's integration tests and by end-to-end tests elsewhere in the
//! workspace; keep the public API stable.
//!
//! ```no_run
//! # async fn t() {
//! use workdesk_server::test_support::{spawn_with, test_database, FakeGoogle};
//! let Some(database_url) = test_database().await else { return }; // skipped: no PostgreSQL
//! let google = FakeGoogle::start().await;
//! google.set_user("google-sub-1", "ada@example.com", "Ada");
//! let config = google.config();
//! let server = spawn_with(&database_url, move |c| c.google = Some(config)).await;
//! // A browser that follows redirects from
//! // `server.url("/v1/auth/google/start?redirect_uri=http://127.0.0.1:<port>/callback&state=…&code_challenge=…&code_challenge_method=S256")`
//! // walks start → fake Google → callback and ends at the app's loopback URI with `?code=…&state=…`.
//! # }
//! ```
//!
//! PostgreSQL, in order:
//! 1. `TEST_DATABASE_URL` — any database on a server where the user may `CREATE DATABASE`; every
//!    [`test_database`] call creates a fresh `workdesk_test_<uuid>` database there (left behind; drop them when
//!    convenient);
//! 2. else one `postgres:16-alpine` container (override with `WORKDESK_TEST_PG_IMAGE`) started through the `docker`
//!    CLI once per test process and removed when the process exits (Unix);
//! 3. else [`test_database`] prints `SKIPPED: no PostgreSQL (set TEST_DATABASE_URL or start Docker)` and returns
//!    `None`, so the test passes as skipped — unless `WORKDESK_TEST_REQUIRE_DB=1` (use it in CI), which panics.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::{json, Value};
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::config::{Config, GoogleConfig, GOOGLE_ISSUERS};
use crate::db::connect_and_migrate;
use crate::mail::{Mailer, Outbox};
use crate::security::{pkce_challenge, random_token};
use crate::state::AppState;
use crate::{build_app, serve};

/// The line printed when a PostgreSQL-backed test is skipped.
pub const SKIP_MESSAGE: &str = "SKIPPED: no PostgreSQL (set TEST_DATABASE_URL or start Docker)";

// ---------------------------------------------------------------------------------------------------------------
// In-process server
// ---------------------------------------------------------------------------------------------------------------

/// The server running in the current tokio runtime on `127.0.0.1:<random port>`. Stops when dropped.
pub struct TestServer {
    pub addr: SocketAddr,
    /// `http://127.0.0.1:<port>` (no trailing slash); also the server's `PUBLIC_URL`.
    pub base_url: String,
    pub state: AppState,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl TestServer {
    /// `base_url` + `path`, e.g. `server.url("/v1/sync/pull")`.
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    /// The server's database pool (for assertions on stored rows, or `close()` to simulate a database outage).
    pub fn pool(&self) -> &PgPool {
        &self.state.pool
    }

    /// Stops the server and waits for it to finish.
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

/// A random JWT secret (64 random bytes as 86 base64url characters).
pub fn random_jwt_secret() -> Vec<u8> {
    format!("{}{}", random_token(), random_token()).into_bytes()
}

/// [`spawn_with`] without changes to the configuration (Google off).
pub async fn spawn(database_url: &str) -> TestServer {
    spawn_with(database_url, |_| {}).await
}

/// Starts the server on `127.0.0.1:0` against `database_url` (migrated first) with a random JWT secret and
/// `public_url` = its own address; `configure` may change the [`Config`] before the start (e.g.
/// `c.google = Some(fake_google.config())`, `c.trust_proxy = true`, `c.rate_limits`). Panics when the server cannot
/// start.
pub async fn spawn_with(database_url: &str, configure: impl FnOnce(&mut Config)) -> TestServer {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap_or_else(|err| panic!("test server: cannot bind 127.0.0.1:0: {err}"));
    start(listener, database_url, configure, None).await
}

/// [`spawn_with`] with invitation emails on: instead of going out, they land in the returned [`Outbox`] (sent from
/// `Workdesk <noreply@example.com>`).
pub async fn spawn_with_mail(
    database_url: &str,
    configure: impl FnOnce(&mut Config),
) -> (TestServer, Outbox) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap_or_else(|err| panic!("test server: cannot bind 127.0.0.1:0: {err}"));
    let from = "Workdesk <noreply@example.com>"
        .parse()
        .unwrap_or_else(|err| panic!("test server: sender address: {err}"));
    let (mailer, outbox) = Mailer::outbox(from);
    let server = start(listener, database_url, configure, Some(mailer)).await;
    (server, outbox)
}

/// [`spawn_with`] on a fixed address: typically the `addr` of a [`TestServer`] that was [shut
/// down](TestServer::shutdown), to simulate a server restart that clients reach at the same URL. Keep the old
/// server's `jwt_secret` in `configure` (`c.jwt_secret = old.state.config.jwt_secret.clone()`) for a restart that
/// still accepts the access tokens it issued. Retries the bind for a few seconds while the old socket is released;
/// panics when the address stays taken.
pub async fn spawn_at(
    addr: SocketAddr,
    database_url: &str,
    configure: impl FnOnce(&mut Config),
) -> TestServer {
    let deadline = Instant::now() + Duration::from_secs(5);
    let listener = loop {
        match tokio::net::TcpListener::bind(addr).await {
            Ok(listener) => break listener,
            Err(_) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(err) => panic!("test server: cannot bind {addr}: {err}"),
        }
    };
    start(listener, database_url, configure, None).await
}

async fn start(
    listener: tokio::net::TcpListener,
    database_url: &str,
    configure: impl FnOnce(&mut Config),
    mailer: Option<Mailer>,
) -> TestServer {
    let addr = listener
        .local_addr()
        .unwrap_or_else(|err| panic!("test server: local address: {err}"));
    let base_url = format!("http://{addr}");
    let mut config = Config::new(database_url, random_jwt_secret(), base_url.clone());
    config.bind_addr = addr;
    config.database_max_connections = 5;
    configure(&mut config);

    let pool = connect_and_migrate(&config.database_url, config.database_max_connections)
        .await
        .unwrap_or_else(|err| panic!("test server: {err}"));
    // What the binary does at start, so a restarted test server is like a restarted one.
    crate::prepare_data(&pool).await;
    let mut state = AppState::new(config, pool);
    if let Some(mailer) = mailer {
        state.mailer = Some(std::sync::Arc::new(mailer));
    }
    let app = build_app(state.clone());
    let (tx, rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let shutdown = async move {
            let _ = rx.await;
        };
        if let Err(err) = serve(listener, app, shutdown).await {
            eprintln!("test server stopped with an error: {err}");
        }
    });
    TestServer {
        addr,
        base_url,
        state,
        shutdown: Some(tx),
        task: Some(task),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Fake Google
// ---------------------------------------------------------------------------------------------------------------

/// Client id / secret the fake Google accepts (and [`FakeGoogle::config`] uses).
pub const FAKE_GOOGLE_CLIENT_ID: &str = "test-client.apps.googleusercontent.com";
pub const FAKE_GOOGLE_CLIENT_SECRET: &str = "test-google-client-secret";

struct IssuedCode {
    challenge: String,
    nonce: String,
    redirect_uri: String,
    claims: Value,
}

#[derive(Default)]
struct FakeGoogleState {
    /// Claims of the account that signs in next; `{"deny": true}` = the user cancels on the consent page.
    claims: Value,
    /// Authorization codes issued and not yet redeemed.
    codes: HashMap<String, IssuedCode>,
    /// The picture served for every picture URL (content type, bytes); `None` = `404`.
    picture: Option<(String, Vec<u8>)>,
    /// The path and query of every picture request, in order.
    picture_requests: Vec<String>,
}

type Shared = Arc<Mutex<FakeGoogleState>>;

fn lock(state: &Shared) -> std::sync::MutexGuard<'_, FakeGoogleState> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// A stand-in for Google's OpenID Connect endpoints on `127.0.0.1:<random port>`.
///
/// - `GET /auth` plays the account chooser: it checks the request (client id, `response_type=code`, `openid` scope,
///   S256 challenge, `state`, `nonce`) and redirects straight back to `redirect_uri` with a code and the `state`
///   (or `error=access_denied` after `set_claims(json!({"deny": true}))`).
/// - `POST /token` checks the client credentials, the code, the PKCE verifier and the redirect URI, and returns an
///   (unsigned) ID token with the claims set by [`FakeGoogle::set_user`] / [`FakeGoogle::set_claims`]; `iss`, `aud`,
///   `iat`, `exp` and `nonce` default to valid values unless the claims give them (`null` removes one).
/// - `GET /pictures/…` plays Google's picture host: [`FakeGoogle::config`] makes the server fetch an account picture
///   `https://<x>.googleusercontent.com/<path>` (a `picture` claim, see [`FakeGoogle::set_claims`]) from
///   `/pictures/<path>` here, which serves the picture set by [`FakeGoogle::set_picture`] (`404` before) and records
///   the request ([`FakeGoogle::picture_requests`]).
pub struct FakeGoogle {
    /// `http://127.0.0.1:<port>`.
    pub base_url: String,
    state: Shared,
    shutdown: Option<oneshot::Sender<()>>,
}

impl FakeGoogle {
    /// Starts the fake (panics when it cannot bind). The default account is
    /// `("100000000000000000001", "ada@example.com", "Ada Lovelace")` with a verified email.
    pub async fn start() -> Self {
        use axum::extract::{Form, Query, State};
        use axum::http::StatusCode;
        use axum::response::{IntoResponse, Redirect, Response};
        use axum::routing::{get, post};

        async fn auth(
            State(st): State<Shared>,
            Query(q): Query<HashMap<String, String>>,
        ) -> Response {
            let get = |k: &str| q.get(k).cloned().unwrap_or_default();
            let Ok(mut url) = url::Url::parse(&get("redirect_uri")) else {
                return (StatusCode::BAD_REQUEST, "redirect_uri").into_response();
            };
            if get("client_id") != FAKE_GOOGLE_CLIENT_ID
                || get("response_type") != "code"
                || !get("scope").split(' ').any(|s| s == "openid")
                || get("code_challenge_method") != "S256"
                || get("code_challenge").is_empty()
                || get("state").is_empty()
                || get("nonce").is_empty()
            {
                return (StatusCode::BAD_REQUEST, "invalid authorization request").into_response();
            }
            let mut st = lock(&st);
            if st.claims.get("deny").and_then(Value::as_bool) == Some(true) {
                url.query_pairs_mut()
                    .append_pair("error", "access_denied")
                    .append_pair("state", &get("state"));
            } else {
                let code = format!("fake-code-{}", Uuid::new_v4().simple());
                let issued = IssuedCode {
                    challenge: get("code_challenge"),
                    nonce: get("nonce"),
                    redirect_uri: get("redirect_uri"),
                    claims: st.claims.clone(),
                };
                st.codes.insert(code.clone(), issued);
                url.query_pairs_mut()
                    .append_pair("code", &code)
                    .append_pair("state", &get("state"));
            }
            Redirect::to(url.as_str()).into_response()
        }

        async fn token(
            State(st): State<Shared>,
            Form(f): Form<HashMap<String, String>>,
        ) -> Response {
            let get = |k: &str| f.get(k).cloned().unwrap_or_default();
            let error = |status: StatusCode, code: &str| {
                (status, axum::Json(json!({ "error": code }))).into_response()
            };
            if get("client_id") != FAKE_GOOGLE_CLIENT_ID
                || get("client_secret") != FAKE_GOOGLE_CLIENT_SECRET
            {
                return error(StatusCode::UNAUTHORIZED, "invalid_client");
            }
            let Some(issued) = lock(&st).codes.remove(&get("code")) else {
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            };
            if get("grant_type") != "authorization_code"
                || pkce_challenge(&get("code_verifier")) != issued.challenge
                || get("redirect_uri") != issued.redirect_uri
            {
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            }
            let now = chrono::Utc::now().timestamp();
            let mut claims = issued.claims.as_object().cloned().unwrap_or_default();
            for (key, default) in [
                ("iss", json!(GOOGLE_ISSUERS[0])),
                ("aud", json!(FAKE_GOOGLE_CLIENT_ID)),
                ("iat", json!(now)),
                ("exp", json!(now + 3600)),
                ("nonce", json!(issued.nonce)),
            ] {
                match claims.get(key) {
                    None => {
                        claims.insert(key.to_string(), default);
                    }
                    Some(Value::Null) => {
                        claims.remove(key);
                    }
                    Some(_) => {}
                }
            }
            let id_token = format!(
                "{}.{}.fake-signature",
                URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#),
                URL_SAFE_NO_PAD.encode(Value::Object(claims).to_string())
            );
            axum::Json(json!({
                "access_token": "fake-google-access-token", "token_type": "Bearer", "expires_in": 3599,
                "scope": "openid email profile", "id_token": id_token
            }))
            .into_response()
        }

        async fn picture(State(st): State<Shared>, uri: axum::http::Uri) -> Response {
            let mut st = lock(&st);
            let requested = uri
                .path_and_query()
                .map(|p| p.as_str().to_string())
                .unwrap_or_default();
            st.picture_requests.push(requested);
            match &st.picture {
                Some((content_type, bytes)) => (
                    [(axum::http::header::CONTENT_TYPE, content_type.clone())],
                    bytes.clone(),
                )
                    .into_response(),
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }

        let state: Shared = Arc::default();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap_or_else(|err| panic!("fake google: cannot bind: {err}"));
        let addr = listener
            .local_addr()
            .unwrap_or_else(|err| panic!("fake google: local address: {err}"));
        let app = axum::Router::new()
            .route("/auth", get(auth))
            .route("/token", post(token))
            .route("/pictures/{*path}", get(picture))
            .with_state(state.clone());
        let (tx, rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });
        let google = FakeGoogle {
            base_url: format!("http://{addr}"),
            state,
            shutdown: Some(tx),
        };
        google.set_user("100000000000000000001", "ada@example.com", "Ada Lovelace");
        google
    }

    /// The server's Google configuration pointing at this fake.
    pub fn config(&self) -> GoogleConfig {
        GoogleConfig {
            client_id: FAKE_GOOGLE_CLIENT_ID.to_string(),
            client_secret: FAKE_GOOGLE_CLIENT_SECRET.to_string(),
            auth_url: format!("{}/auth", self.base_url),
            token_url: format!("{}/token", self.base_url),
            issuers: GOOGLE_ISSUERS.iter().map(|s| s.to_string()).collect(),
            picture_fetch_base: Some(format!("{}/pictures", self.base_url)),
        }
    }

    /// The picture served for every account picture from now on (e.g. `("image/png", <PNG bytes>)`).
    pub fn set_picture(&self, content_type: &str, bytes: Vec<u8>) {
        lock(&self.state).picture = Some((content_type.to_string(), bytes));
    }

    /// The path and query of every picture request so far, e.g. `/pictures/a/ACg8oc=s96-c`.
    pub fn picture_requests(&self) -> Vec<String> {
        lock(&self.state).picture_requests.clone()
    }

    /// The Google account (verified email) that signs in next.
    pub fn set_user(&self, subject: &str, email: &str, name: &str) {
        self.set_claims(
            json!({ "sub": subject, "email": email, "email_verified": true, "name": name }),
        );
    }

    /// Raw ID token claims for the next sign-ins, e.g. `{"sub", "email", "email_verified", "name"}` plus overrides
    /// of `iss` / `aud` / `exp` / `nonce` (`null` removes one); `{"deny": true}` makes the user cancel.
    pub fn set_claims(&self, claims: Value) {
        lock(&self.state).claims = claims;
    }
}

impl Drop for FakeGoogle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Throwaway databases
// ---------------------------------------------------------------------------------------------------------------

struct PgServer {
    /// A maintenance database on the server (used for `CREATE DATABASE`).
    admin_url: url::Url,
}

static PG_SERVER: OnceLock<Result<PgServer, String>> = OnceLock::new();

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes"))
}

fn pg_server() -> Result<&'static PgServer, &'static str> {
    PG_SERVER
        .get_or_init(|| match std::env::var("TEST_DATABASE_URL") {
            Ok(url) if !url.trim().is_empty() => url::Url::parse(url.trim())
                .map(|admin_url| PgServer { admin_url })
                .map_err(|e| format!("TEST_DATABASE_URL is not a valid URL: {e}")),
            _ => start_docker_postgres(),
        })
        .as_ref()
        .map_err(String::as_str)
}

/// Creates a fresh, empty database and returns its URL, or `None` after printing [`SKIP_MESSAGE`] when no
/// PostgreSQL is available. See the module docs.
pub async fn test_database() -> Option<String> {
    let server = match pg_server() {
        Ok(server) => server,
        Err(reason) => {
            if env_flag("WORKDESK_TEST_REQUIRE_DB") {
                panic!(
                    "PostgreSQL is required (WORKDESK_TEST_REQUIRE_DB=1) but unavailable: {reason}"
                );
            }
            eprintln!("{SKIP_MESSAGE}");
            eprintln!("  ({reason})");
            return None;
        }
    };

    let name = format!("workdesk_test_{}", Uuid::new_v4().simple());
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut conn = loop {
        match PgConnection::connect(server.admin_url.as_str()).await {
            Ok(conn) => break conn,
            Err(_) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Err(err) => panic!("cannot connect to the test PostgreSQL server: {err}"),
        }
    };
    // `name` is generated above (letters, digits, underscores), so it is safe to splice in.
    if let Err(err) = sqlx::raw_sql(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
        .execute(&mut conn)
        .await
    {
        panic!("CREATE DATABASE failed: {err}");
    }
    let _ = conn.close().await;

    let mut url = server.admin_url.clone();
    url.set_path(&format!("/{name}"));
    Some(url.to_string())
}

/// Starts `postgres:16-alpine` (or `WORKDESK_TEST_PG_IMAGE`) on a random localhost port and waits until it accepts
/// connections.
fn start_docker_postgres() -> Result<PgServer, String> {
    let docker_ok = Command::new("docker")
        .args(["version", "--format", "{{.Server.Version}}"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !docker_ok {
        return Err("Docker is not reachable".to_string());
    }

    let image = std::env::var("WORKDESK_TEST_PG_IMAGE")
        .unwrap_or_else(|_| "postgres:16-alpine".to_string());
    let output = Command::new("docker")
        .args([
            "run",
            "-d",
            "--rm",
            "--label",
            "io.workdesk.server-tests=1",
            "-e",
            "POSTGRES_PASSWORD=postgres",
            "-p",
            "127.0.0.1::5432",
            &image,
            "-c",
            "fsync=off",
            "-c",
            "synchronous_commit=off",
            "-c",
            "full_page_writes=off",
            "-c",
            "max_connections=500",
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("docker run failed: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "docker run {image} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
    spawn_reaper(&id);

    let port_out = Command::new("docker")
        .args(["port", &id, "5432/tcp"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("docker port failed: {e}"))?;
    let port: u16 = String::from_utf8_lossy(&port_out.stdout)
        .lines()
        .filter_map(|l| l.trim().rsplit(':').next()?.parse().ok())
        .next()
        .ok_or_else(|| format!("cannot read the mapped port of container {id}"))?;

    // The image first initializes the cluster with a server that does not listen on TCP, so `pg_isready -h
    // 127.0.0.1` only succeeds once the final server is up.
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let ready = Command::new("docker")
            .args([
                "exec",
                &id,
                "pg_isready",
                "-q",
                "-h",
                "127.0.0.1",
                "-U",
                "postgres",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ready {
            break;
        }
        if Instant::now() > deadline {
            return Err(format!("PostgreSQL container {id} did not become ready"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    let admin_url = url::Url::parse(&format!(
        "postgres://postgres:postgres@127.0.0.1:{port}/postgres"
    ))
    .map_err(|e| e.to_string())?;
    Ok(PgServer { admin_url })
}

/// Removes the container once this (test) process exits.
#[cfg(unix)]
#[allow(clippy::zombie_processes)] // detached on purpose: it must outlive this process
fn spawn_reaper(container_id: &str) {
    let pid = std::process::id();
    let script = format!(
        "while kill -0 {pid} 2>/dev/null; do sleep 1; done; docker rm -f {container_id} >/dev/null 2>&1"
    );
    let _ = Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(not(unix))]
fn spawn_reaper(container_id: &str) {
    eprintln!("note: remove the test PostgreSQL container when done: docker rm -f {container_id}");
}
