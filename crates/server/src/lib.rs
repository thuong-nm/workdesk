//! Workdesk sign-in & sync server.
//!
//! Implements the wire protocol of `docs/sync-protocol.md` (version [`protocol::PROTOCOL_VERSION`]):
//!
//! | Route | |
//! |---|---|
//! | `GET /v1/auth/providers` | `{"providers": ["google"]}` or `[]` |
//! | `GET /v1/auth/google/start`, `GET /v1/auth/google/callback` | browser sign-in with Google ([`oauth`]) |
//! | `POST /v1/auth/google/exchange` | one-time code + PKCE verifier → Tokens |
//! | `POST /v1/auth/refresh` | refresh-token rotation with reuse detection ([`auth`]) |
//! | `POST /v1/auth/logout`, `GET /v1/auth/me` | Bearer |
//! | `PUT`/`DELETE /v1/me/avatar` | Bearer; the account's uploaded avatar, else its Google picture ([`avatar`]) |
//! | `POST /v1/sync/push`, `GET /v1/sync/pull` | Bearer; last writer wins per field ([`sync`], [`merge`]); `?workspace=` for a project; the server numbers tasks ([`numbers`]) and keeps a project's people to its members ([`projects`]) |
//! | `GET`/`POST /v1/projects`, `DELETE /v1/projects/{id}`, `…/invites`, `…/invites/{email}`, `…/join`, `…/decline`, `…/members/{user_id}` (`DELETE`; `PATCH` since version 4) | Bearer, version 3; shared workspaces and roles ([`projects`]) |
//! | `GET /v1/notifications` | Bearer, version 5 (served from version 3, like `/v1/projects`); what others did that concerns the caller ([`notifications`]) |
//! | `GET`/`HEAD /healthz` | `200 {"status":"ok","protocol":5}` / `503 {"status":"unavailable",…}` |
//! | `POST /v1/admin/login`, `…/logout`, `…/password`, `GET /v1/admin/me`, `…/overview`, `…/users` | the admin page's API: a session cookie, not versioned, not part of the sync protocol ([`admin`]) |
//! | `POST /v1/stats/event` | the website's anonymous counts, always `204`, not versioned ([`stats`]) |
//!
//! Every response carries `Workdesk-Protocol: 5`; version-4 requests are still served (without drawings), and so are
//! version-3 requests (no roles but owner and `editor`; a developer's version-3 request for its project gets `426`)
//! and version-2 requests (the personal workspace only, without field stamps). A `/v1/*` request announcing any other version, or none, gets `426
//! unsupported_protocol` ([`protocol`]); the browser routes of the Google sign-in are not versioned. Request bodies
//! are limited to 5 MiB (`413 payload_too_large`).
//!
//! # Configuration (environment)
//!
//! | Variable | |
//! |---|---|
//! | `DATABASE_URL` | **Required.** PostgreSQL URL, e.g. `postgres://workdesk:…@127.0.0.1:5432/workdesk`. Migrations run at start. |
//! | `JWT_SECRET` | **Required.** HS256 key of the access tokens, at least 32 bytes (`openssl rand -base64 48`); the server refuses to start otherwise. Changing it signs everybody out of their current access token (refresh tokens keep working). |
//! | `BIND_ADDR` | Listen address, default `127.0.0.1:8790`. |
//! | `PUBLIC_URL` | The externally visible base URL, e.g. `https://workdesk.example.com`. The Google redirect URI is `<PUBLIC_URL>/v1/auth/google/callback`. Required when Google is configured; otherwise defaults to `http://<BIND_ADDR>`. |
//! | `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | A Google OAuth client of type *Web application*. Both or neither: with neither, `/v1/auth/providers` is `[]` and the Google routes answer 404. |
//! | `SMTP_HOST` | Invitation emails (DECISIONS D99): the SMTP server, e.g. `smtp.gmail.com`. Unset = the server sends no email. With it: |
//! | `SMTP_PORT`, `SMTP_TLS` | `starttls` (default, port 587), `tls` (port 465) or `none` (port 25, a relay on the same host); `SMTP_PORT` overrides the port. |
//! | `SMTP_USERNAME`, `SMTP_PASSWORD` | Both or neither. The password is used verbatim (spaces included) and never logged. |
//! | `SMTP_FROM` | **Required with `SMTP_HOST`.** The sender, e.g. `Workdesk <noreply@example.com>`. Replies go to the inviter. Check the settings with `workdesk-server --send-test-email <address> [en\|vi\|zh]`. |
//! | `TRUST_PROXY` | `true` behind a reverse proxy: the client IP of the rate limits is then the right-most `X-Forwarded-For` entry, else `X-Real-IP` (nginx: `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;` and `proxy_set_header X-Real-IP $remote_addr;`). Default `false` (the socket peer). |
//! | `STATS_GITHUB_REPO` | `owner/name` of the GitHub repository whose release downloads the admin page shows, default `thuong-nm/workdesk`; `none` turns it off. |
//! | `RUST_LOG` | Log filter, default `info,sqlx=warn`. Logs show method, path (never the query string) and status; tokens, codes and secrets are never logged. |
//!
//! # Admin page
//!
//! `workdesk-server --set-admin-password <username>` creates an account of the admin page (`/admin` on the
//! website), or sets a new password for an existing one and signs it out everywhere. It reads the password from its
//! standard input and needs only `DATABASE_URL` (it runs the migrations first). `scripts/create-admin.sh` runs it
//! on the host over SSH.
//!
//! # Embedding (what the binary does)
//!
//! ```no_run
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! use workdesk_server::{build_app, connect_and_migrate, prepare_data, serve, AppState, Config};
//! let config = Config::from_env()?;
//! let pool = connect_and_migrate(&config.database_url, config.database_max_connections).await?;
//! prepare_data(&pool).await;
//! let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
//! serve(listener, build_app(AppState::new(config, pool)), std::future::pending()).await?;
//! # Ok(()) }
//! ```
//!
//! # Tests
//!
//! With the cargo feature `test-support`, [`test_support`] provides a throwaway PostgreSQL database per test
//! (`TEST_DATABASE_URL`, else one Docker container per test process), the server in-process on a random port and a
//! fake Google. This crate's tests enable the feature through a self dev-dependency; another crate's tests add
//! `workdesk-server = { path = "…", features = ["test-support"] }` to their dev-dependencies.

pub mod admin;
pub mod auth;
pub mod avatar;
pub mod config;
pub mod db;
pub mod error;
pub mod extract;
pub mod mail;
pub mod merge;
pub mod notifications;
pub mod numbers;
pub mod oauth;
pub mod projects;
pub mod protocol;
pub mod security;
pub mod state;
pub mod stats;
pub mod sync;
#[cfg(feature = "test-support")]
pub mod test_support;
pub mod web;

use std::future::Future;
use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request};
use axum::http::header::{ALLOW, CONTENT_LENGTH, CONTENT_TYPE, RETRY_AFTER};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::Router;
use futures_core::Stream;
use sqlx::PgPool;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::{DefaultOnFailure, DefaultOnResponse, TraceLayer};
use tower_http::LatencyUnit;
use tracing::Level;

pub use config::{Config, ConfigError, GoogleConfig, MailConfig, RateLimits, SmtpTls};
pub use db::{connect_and_migrate, DbError};
pub use error::ApiError;
pub use protocol::{PROTOCOL_HEADER, PROTOCOL_VERSION};
pub use state::AppState;

/// Maximum request body size (5 MiB).
pub const MAX_BODY_BYTES: usize = 5 * 1024 * 1024;
/// Bodies declared larger than [`MAX_BODY_BYTES`] but at most this size are read and discarded before the `413`
/// (see [`reject_oversized_body`]); larger ones are refused at once.
const MAX_DRAIN_BYTES: u64 = 64 * 1024 * 1024;
const DRAIN_TIMEOUT: Duration = Duration::from_secs(30);

/// The HTTP application (routes + middleware). Serve it with [`serve`] (or
/// `into_make_service_with_connect_info::<SocketAddr>()`) so the rate limits see the peer address.
pub fn build_app(state: AppState) -> Router {
    let auth = Router::new()
        .route("/providers", get(oauth::providers))
        .route("/google/start", get(oauth::google_start))
        .route("/google/callback", get(oauth::google_callback))
        .route("/google/exchange", post(oauth::google_exchange))
        .route("/refresh", post(auth::refresh))
        .route("/logout", post(auth::logout))
        .route("/me", get(auth::me));
    let me = Router::new().route("/avatar", put(avatar::put).delete(avatar::delete));
    let sync = Router::new()
        .route("/push", post(sync::push))
        .route("/pull", get(sync::pull));
    let projects = Router::new()
        .route("/v1/projects", get(projects::list).post(projects::register))
        .route("/v1/projects/{id}", delete(projects::delete))
        .route("/v1/projects/{id}/invites", post(projects::invite))
        .route(
            "/v1/projects/{id}/invites/{email}",
            delete(projects::cancel_invite),
        )
        .route("/v1/projects/{id}/join", post(projects::join))
        .route("/v1/projects/{id}/decline", post(projects::decline))
        .route(
            "/v1/projects/{id}/members/{user_id}",
            delete(projects::remove_member).patch(projects::set_role),
        )
        .route("/v1/notifications", get(notifications::list))
        .route_layer(axum::middleware::from_fn(projects::require_version));
    let admin = Router::new()
        .route("/login", post(admin::login))
        .route("/logout", post(admin::logout))
        .route("/password", post(admin::change_password))
        .route("/me", get(admin::me))
        .route("/overview", get(admin::overview))
        .route("/users", get(admin::users))
        .layer(axum::middleware::map_response(admin::no_store));

    Router::new()
        .nest("/v1/auth", auth)
        .nest("/v1/me", me)
        .nest("/v1/sync", sync)
        .merge(projects)
        .nest("/v1/admin", admin)
        .route("/v1/stats/event", post(stats::event))
        .route("/healthz", get(web::healthz))
        .fallback(web::not_found)
        .with_state(state)
        // Innermost first: limits, then the contract's error shape, then versioning, then the version header.
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(RequestBodyLimitLayer::new(MAX_BODY_BYTES))
        .layer(axum::middleware::from_fn(reject_oversized_body))
        .layer(axum::middleware::map_response(normalize_error_response))
        .layer(axum::middleware::from_fn(protocol::check_version))
        .layer(axum::middleware::from_fn(protocol::add_version_header))
        .layer(
            TraceLayer::new_for_http()
                // Method and path only: query strings hold codes and states (google/start, callback); headers hold
                // tokens. Neither is ever logged.
                .make_span_with(|req: &Request| {
                    tracing::info_span!("http", method = %req.method(), path = %req.uri().path())
                })
                .on_response(DefaultOnResponse::new().level(Level::INFO).latency_unit(LatencyUnit::Millis))
                .on_failure(DefaultOnFailure::new().level(Level::ERROR)),
        )
}

/// Answers `413 payload_too_large` for a body whose `Content-Length` exceeds [`MAX_BODY_BYTES`], after reading and
/// discarding it (bounded in size and time): answering while the client is still uploading and then closing makes
/// the kernel send a TCP reset that often destroys the 413 before the client reads it.
async fn reject_oversized_body(req: Request, next: Next) -> Response {
    let declared = req
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    match declared {
        Some(len) if len > MAX_BODY_BYTES as u64 => {
            if len <= MAX_DRAIN_BYTES {
                let mut stream = req.into_body().into_data_stream();
                let drain = async {
                    while let Some(chunk) =
                        std::future::poll_fn(|cx| std::pin::Pin::new(&mut stream).poll_next(cx))
                            .await
                    {
                        if chunk.is_err() {
                            break;
                        }
                    }
                };
                let _ = tokio::time::timeout(DRAIN_TIMEOUT, drain).await;
            }
            ApiError::PayloadTooLarge.into_response()
        }
        _ => next.run(req).await,
    }
}

/// Gives error responses produced outside the handlers (405, the body-limit layer's 413, …) the contract's JSON
/// body. JSON (ours) and HTML (the browser pages) responses pass through untouched.
async fn normalize_error_response(response: Response) -> Response {
    let status = response.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return response;
    }
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if content_type.starts_with("application/json") || content_type.starts_with("text/html") {
        return response;
    }
    let mut replacement = error::error_for_status(status);
    for name in [ALLOW, RETRY_AFTER] {
        if let Some(value) = response.headers().get(&name) {
            replacement.headers_mut().insert(name, value.clone());
        }
    }
    replacement
}

/// Serves `app` on `listener` (with peer addresses for the rate limits) until `shutdown` resolves, then finishes
/// the requests in flight.
pub async fn serve(
    listener: tokio::net::TcpListener,
    app: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
}

/// Brings the stored data in line with what this release enforces, once at start before serving (the binary, and
/// the server of `test_support`). Each step is idempotent; one that fails is logged and runs again at the next start.
/// Logs counts only.
///
/// 1. every project member gets its member person ([`projects::backfill_member_people`]);
/// 2. a project's people other than its members' are deleted, and its tasks' `assignees` keep its live people only
///    ([`projects::remove_free_people`]);
/// 3. every member person shows its account's avatar ([`avatar::sync_member_avatars`]);
/// 4. every stored task gets its number ([`numbers::backfill`]).
pub async fn prepare_data(pool: &PgPool) {
    match projects::backfill_member_people(pool).await {
        Ok(0) => {}
        Ok(stored) => tracing::info!(stored, "member people stored"),
        Err(err) => {
            tracing::warn!(error = %err, "cannot store member people; trying again at the next start")
        }
    }
    match projects::remove_free_people(pool).await {
        Ok(removed) if removed.people == 0 => {}
        Ok(removed) => tracing::info!(
            people = removed.people,
            tasks = removed.tasks,
            "people of projects who are not members deleted"
        ),
        Err(err) => tracing::warn!(
            error = %err,
            "cannot delete the people of projects who are not members; trying again at the next start"
        ),
    }
    match avatar::sync_member_avatars(pool).await {
        Ok(0) => {}
        Ok(changed) => tracing::info!(changed, "member people's avatars updated"),
        Err(err) => tracing::warn!(
            error = %err,
            "cannot update the avatars of member people; trying again at the next start"
        ),
    }
    match numbers::backfill(pool).await {
        Ok(0) => {}
        Ok(numbered) => tracing::info!(numbered, "tasks numbered"),
        Err(err) => {
            tracing::warn!(error = %err, "cannot number tasks; trying again at the next start")
        }
    }
}

/// Background housekeeping: trims the rate limiters every minute and runs [`purge_expired`] every hour.
pub fn spawn_maintenance(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        let mut ticks: u64 = 0;
        loop {
            ticker.tick().await;
            state.limiters.retain_recent();
            if let Some(mailer) = &state.mailer {
                mailer.limits().retain_recent();
            }
            if ticks.is_multiple_of(60) {
                if let Err(err) = purge_expired(&state.pool).await {
                    tracing::warn!(error = %err, "maintenance: purge failed");
                }
            }
            ticks = ticks.wrapping_add(1);
        }
    })
}

/// Deletes sign-in flows and refresh tokens a day after they expired, revokes sessions without a live refresh token,
/// deletes sessions revoked more than 30 days ago, expired sessions of the admin page and notifications older than
/// [`notifications::RETENTION_DAYS`].
pub async fn purge_expired(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM admin_sessions WHERE expires_at < now()")
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM oauth_flows WHERE expires_at < now() - interval '1 day'")
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM refresh_tokens WHERE expires_at < now() - interval '1 day'")
        .execute(pool)
        .await?;
    sqlx::query(
        "UPDATE sessions s SET revoked_at = now() WHERE s.revoked_at IS NULL \
         AND s.last_seen_at < now() - interval '31 days' \
         AND NOT EXISTS (SELECT 1 FROM refresh_tokens rt WHERE rt.session_id = s.id AND rt.expires_at > now())",
    )
    .execute(pool)
    .await?;
    sqlx::query("DELETE FROM sessions WHERE revoked_at < now() - interval '30 days'")
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM notifications WHERE created_at < now() - make_interval(days => $1)")
        .bind(notifications::RETENTION_DAYS)
        .execute(pool)
        .await?;
    Ok(())
}
