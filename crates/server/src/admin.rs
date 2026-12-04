//! The admin page's API (`/v1/admin/*`, DECISIONS D113): an operator signs in with a username and password and
//! reads numbers about the service — website visits and download clicks ([`crate::stats`]), release downloads from
//! GitHub, and accounts. Read-only: nothing here changes a user's data.
//!
//! | Route | |
//! |---|---|
//! | `POST /v1/admin/login` | `{"username","password"}` → `200 {"username"}` and the session cookie; `401 invalid_credentials` |
//! | `POST /v1/admin/logout` | `{}` → `204`, the cookie cleared |
//! | `GET /v1/admin/me` | `{"username"}` |
//! | `POST /v1/admin/password` | `{"current","new"}` → `204`; the admin's other sessions are signed out |
//! | `GET /v1/admin/overview?days=30` | the numbers of the last `days` UTC days (1–366) |
//! | `GET /v1/admin/users` | the accounts with their activity, most recently active first |
//!
//! Not versioned: no `Workdesk-Protocol` header is needed ([`crate::protocol::UNVERSIONED_PREFIXES`]). The session is
//! an opaque token in the cookie [`COOKIE`] (`HttpOnly; SameSite=Strict; Path=/v1/admin`, plus `Secure` when
//! `PUBLIC_URL` is https), stored as SHA-256 and valid [`SESSION_TTL_HOURS`] hours. Every `POST` takes a JSON body,
//! which a cross-site form cannot send; together with `SameSite=Strict` that keeps other sites from acting for a
//! signed-in admin. Accounts are created on the host with `workdesk-server --set-admin-password <username>`
//! ([`set_password`]); passwords are stored as argon2id hashes and never logged.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration as StdDuration, Instant};

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{FromRequestParts, State};
use axum::http::header::{CACHE_CONTROL, COOKIE as COOKIE_HEADER, SET_COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery, ClientIp};
use crate::security::{hash_token, random_bytes, random_token, Limited};
use crate::state::AppState;

/// The session cookie's name.
pub const COOKIE: &str = "wd_admin";
/// How long a sign-in lasts.
pub const SESSION_TTL_HOURS: i64 = 12;
/// Shortest accepted password, in characters.
pub const PASSWORD_MIN_CHARS: usize = 8;
/// Longest accepted password, in characters (argon2 hashes any length; this bounds the work per request).
pub const PASSWORD_MAX_CHARS: usize = 256;
/// What a username may be, for messages.
pub const USERNAME_RULE: &str =
    "A username is 3 to 64 characters: letters, digits, '.', '_' or '-'.";
/// Longest period `GET /v1/admin/overview` reports, in days.
pub const MAX_DAYS: u32 = 366;
/// How long release download counts from GitHub are reused before they are asked for again.
const GITHUB_TTL: StdDuration = StdDuration::from_secs(15 * 60);
/// Most accounts `GET /v1/admin/users` lists.
const USERS_LIMIT: i64 = 2000;

// ---------------------------------------------------------------------------------------------------------------
// Passwords and accounts
// ---------------------------------------------------------------------------------------------------------------

/// Lowercases and checks a username; `None` when it breaks [`USERNAME_RULE`].
pub fn normalize_username(raw: &str) -> Option<String> {
    let name = raw.trim().to_ascii_lowercase();
    let valid = (3..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    valid.then_some(name)
}

/// Checks a new password; the error is a sentence for the operator.
pub fn check_new_password(password: &str) -> Result<(), String> {
    let chars = password.chars().count();
    if chars < PASSWORD_MIN_CHARS {
        return Err(format!(
            "The password must be at least {PASSWORD_MIN_CHARS} characters."
        ));
    }
    if chars > PASSWORD_MAX_CHARS {
        return Err(format!(
            "The password must be at most {PASSWORD_MAX_CHARS} characters."
        ));
    }
    if password.trim().is_empty() {
        return Err("The password cannot be only spaces.".into());
    }
    Ok(())
}

/// An argon2id PHC string (argon2's default parameters: 19 MiB, 2 passes) with a random salt.
pub fn hash_password(password: &str) -> Result<String, ApiError> {
    let salt = SaltString::encode_b64(&random_bytes::<16>()).map_err(ApiError::internal)?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(ApiError::internal)
}

/// Whether `password` matches the PHC string `hash` (false for a malformed hash).
pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
}

/// Checked against when the username is unknown, so a wrong username costs the same time as a wrong password.
static DUMMY_HASH: LazyLock<String> =
    LazyLock::new(|| hash_password(&random_token()).unwrap_or_default());

/// argon2 takes tens of milliseconds of CPU: off the async workers.
async fn verify_blocking(password: String, hash: String) -> Result<bool, ApiError> {
    tokio::task::spawn_blocking(move || verify_password(&password, &hash))
        .await
        .map_err(ApiError::internal)
}

async fn hash_blocking(password: String) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(ApiError::internal)?
}

/// What [`set_password`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetPassword {
    /// A new admin account.
    Created,
    /// The account existed: new password, and every session of it signed out.
    Changed,
}

/// Creates the admin account `username` with `password`, or gives the existing one that password and signs it out
/// everywhere. Used by `workdesk-server --set-admin-password` and the tests.
pub async fn set_password(
    pool: &PgPool,
    username: &str,
    password: &str,
) -> Result<SetPassword, ApiError> {
    let username =
        normalize_username(username).ok_or_else(|| ApiError::field("username", USERNAME_RULE))?;
    check_new_password(password).map_err(|msg| ApiError::field("password", msg))?;
    let hash = hash_blocking(password.to_string()).await?;
    let mut tx = pool.begin().await?;
    // `xmax = 0` only for a row this statement inserted.
    let row = sqlx::query(
        "INSERT INTO admin_users (id, username, password_hash) VALUES ($1, $2, $3) \
         ON CONFLICT (username) DO UPDATE SET password_hash = EXCLUDED.password_hash, updated_at = now() \
         RETURNING id, (xmax = 0) AS created",
    )
    .bind(Uuid::new_v4())
    .bind(&username)
    .bind(&hash)
    .fetch_one(&mut *tx)
    .await?;
    let id: Uuid = row.try_get("id")?;
    let created: bool = row.try_get("created")?;
    if !created {
        sqlx::query("DELETE FROM admin_sessions WHERE admin_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(if created {
        SetPassword::Created
    } else {
        SetPassword::Changed
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------------------------------------------

/// The session token from the `Cookie` header(s).
fn cookie_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(COOKIE_HEADER)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty() && value.len() <= 128)
}

fn cookie_header(value: &str, max_age_secs: i64, secure: bool) -> HeaderValue {
    let secure = if secure { "; Secure" } else { "" };
    let cookie = format!(
        "{COOKIE}={value}; Path=/v1/admin; Max-Age={max_age_secs}; HttpOnly; SameSite=Strict{secure}"
    );
    // The token is base64url, so the value is always a valid header.
    HeaderValue::from_str(&cookie).unwrap_or_else(|_| HeaderValue::from_static(""))
}

fn secure_cookies(state: &AppState) -> bool {
    state.config.public_url.starts_with("https://")
}

/// A signed-in admin (a live session from the cookie).
#[derive(Debug, Clone)]
pub struct AdminSession {
    pub admin_id: Uuid,
    pub username: String,
    token_hash: Vec<u8>,
}

impl FromRequestParts<AppState> for AdminSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = cookie_token(&parts.headers).ok_or(ApiError::Unauthorized)?;
        let token_hash = hash_token(token);
        let row = sqlx::query(
            "SELECT a.id, a.username FROM admin_sessions s JOIN admin_users a ON a.id = s.admin_id \
             WHERE s.token_hash = $1 AND s.expires_at > now()",
        )
        .bind(&token_hash)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(ApiError::Unauthorized)?;
        Ok(AdminSession {
            admin_id: row.try_get("id")?,
            username: row.try_get("username")?,
            token_hash,
        })
    }
}

/// Every admin response: never cached, never indexed.
pub async fn no_store(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    response
}

// ---------------------------------------------------------------------------------------------------------------
// Sign-in, sign-out, password
// ---------------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct MeJson {
    pub username: String,
}

/// `POST /v1/admin/login`.
pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(req): ApiJson<LoginRequest>,
) -> Result<Response, ApiError> {
    state.limiters.check(Limited::AdminLogin, &ip)?;
    let username = normalize_username(&req.username);
    let account: Option<(Uuid, String)> = match &username {
        Some(name) => {
            sqlx::query_as("SELECT id, password_hash FROM admin_users WHERE username = $1")
                .bind(name)
                .fetch_optional(&state.pool)
                .await?
        }
        None => None,
    };
    let (admin_id, hash) = match account {
        Some((id, hash)) => (Some(id), hash),
        None => (None, DUMMY_HASH.clone()),
    };
    let password_ok = req.password.chars().count() <= PASSWORD_MAX_CHARS
        && verify_blocking(req.password, hash).await?;
    let (Some(admin_id), true, Some(username)) = (admin_id, password_ok, username) else {
        // Neither the username nor the password is logged: a password typed into the wrong field would end up there.
        tracing::info!("admin sign-in refused");
        return Err(ApiError::InvalidCredentials);
    };

    let token = random_token();
    let expires_at = Utc::now() + Duration::hours(SESSION_TTL_HOURS);
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO admin_sessions (token_hash, admin_id, expires_at) VALUES ($1, $2, $3)",
    )
    .bind(hash_token(&token))
    .bind(admin_id)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE admin_users SET last_login_at = now() WHERE id = $1")
        .bind(admin_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(admin = %username, "admin signed in");

    let mut response = Json(MeJson { username }).into_response();
    response.headers_mut().insert(
        SET_COOKIE,
        cookie_header(&token, SESSION_TTL_HOURS * 3600, secure_cookies(&state)),
    );
    Ok(response)
}

/// `POST /v1/admin/logout` (body `{}`).
pub async fn logout(
    State(state): State<AppState>,
    session: AdminSession,
    ApiJson(_): ApiJson<serde_json::Value>,
) -> Result<Response, ApiError> {
    sqlx::query("DELETE FROM admin_sessions WHERE token_hash = $1")
        .bind(&session.token_hash)
        .execute(&state.pool)
        .await?;
    tracing::info!(admin = %session.username, "admin signed out");
    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .insert(SET_COOKIE, cookie_header("", 0, secure_cookies(&state)));
    Ok(response)
}

/// `GET /v1/admin/me`.
pub async fn me(session: AdminSession) -> Json<MeJson> {
    Json(MeJson {
        username: session.username,
    })
}

#[derive(Deserialize)]
pub struct PasswordRequest {
    pub current: String,
    pub new: String,
}

/// `POST /v1/admin/password`: `400 validation` (`current` wrong, `new` too short…) or `204`.
pub async fn change_password(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    session: AdminSession,
    ApiJson(req): ApiJson<PasswordRequest>,
) -> Result<StatusCode, ApiError> {
    state.limiters.check(Limited::AdminLogin, &ip)?;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM admin_users WHERE id = $1")
        .bind(session.admin_id)
        .fetch_one(&state.pool)
        .await?;
    let current_ok = req.current.chars().count() <= PASSWORD_MAX_CHARS
        && verify_blocking(req.current, hash).await?;
    if !current_ok {
        return Err(ApiError::field("current", "The current password is wrong."));
    }
    check_new_password(&req.new).map_err(|msg| ApiError::field("new", msg))?;
    let new_hash = hash_blocking(req.new).await?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE admin_users SET password_hash = $1, updated_at = now() WHERE id = $2")
        .bind(&new_hash)
        .bind(session.admin_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM admin_sessions WHERE admin_id = $1 AND token_hash <> $2")
        .bind(session.admin_id)
        .bind(&session.token_hash)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(admin = %session.username, "admin password changed");
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------------------------------------------
// Release downloads (GitHub)
// ---------------------------------------------------------------------------------------------------------------

/// One file of a release and how many times it was downloaded.
#[derive(Debug, Clone, Serialize)]
pub struct AssetJson {
    pub name: String,
    /// [`asset_kind`].
    pub kind: &'static str,
    pub downloads: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReleaseJson {
    pub tag: String,
    /// Milliseconds since the Unix epoch.
    pub published_at: Option<i64>,
    pub prerelease: bool,
    pub assets: Vec<AssetJson>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GithubJson {
    pub repo: String,
    /// When the counts were read from GitHub (ms); `None` when they never could be.
    pub fetched_at: Option<i64>,
    /// Why the last attempt failed, when it did (the counts shown are then the last good ones, if any).
    pub error: Option<String>,
    pub releases: Vec<ReleaseJson>,
}

/// What a release file is (RELEASING.md names them): `windows` (installer, also the update), `macos` (the `.dmg`),
/// `macos_update` (`.app.tar.gz`), `linux` (AppImage, also the update), `feed` (`latest.json`, fetched by every
/// update check), `other`; `None` for signatures.
pub fn asset_kind(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".sig") {
        return None;
    }
    let kind = if lower == "latest.json" {
        "feed"
    } else if lower.ends_with(".exe") || lower.ends_with(".msi") || lower.ends_with(".msix") {
        "windows"
    } else if lower.ends_with(".dmg") {
        "macos"
    } else if lower.ends_with(".app.tar.gz") {
        "macos_update"
    } else if lower.ends_with(".appimage") || lower.ends_with(".deb") || lower.ends_with(".rpm") {
        "linux"
    } else {
        "other"
    };
    Some(kind)
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    /// RFC 3339 (chrono is built without serde here).
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    download_count: u64,
}

#[derive(Default)]
struct GithubCached {
    /// The last good answer: when, and the releases.
    good: Option<(i64, Vec<ReleaseJson>)>,
    error: Option<String>,
    attempted: Option<Instant>,
}

/// Release download counts, read from GitHub's public API at most once per [`GITHUB_TTL`] (60 unauthenticated
/// requests per hour are allowed per address).
#[derive(Default)]
pub struct GithubCache {
    inner: Mutex<GithubCached>,
}

impl GithubCache {
    fn snapshot(&self, repo: &str) -> GithubJson {
        let cached = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let (fetched_at, releases) = match &cached.good {
            Some((at, releases)) => (Some(*at), releases.clone()),
            None => (None, Vec::new()),
        };
        GithubJson {
            repo: repo.to_string(),
            fetched_at,
            error: cached.error.clone(),
            releases,
        }
    }

    /// The counts, asking GitHub first when the last attempt is older than [`GITHUB_TTL`].
    pub async fn get(&self, http: &reqwest::Client, repo: &str) -> GithubJson {
        let due = {
            let cached = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            cached.attempted.is_none_or(|at| at.elapsed() >= GITHUB_TTL)
        };
        if due {
            let result = fetch_releases(http, repo).await;
            let mut cached = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            cached.attempted = Some(Instant::now());
            match result {
                Ok(releases) => {
                    cached.good = Some((Utc::now().timestamp_millis(), releases));
                    cached.error = None;
                }
                Err(err) => {
                    tracing::warn!(error = %err, "cannot read release downloads from GitHub");
                    cached.error = Some(err);
                }
            }
        }
        self.snapshot(repo)
    }
}

async fn fetch_releases(http: &reqwest::Client, repo: &str) -> Result<Vec<ReleaseJson>, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=100");
    let response = http
        .get(url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .send()
        .await
        .map_err(|err| format!("GitHub cannot be reached: {err}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("GitHub answered {status}"));
    }
    let releases: Vec<GhRelease> = response
        .json()
        .await
        .map_err(|err| format!("GitHub's answer could not be read: {err}"))?;
    Ok(releases
        .into_iter()
        .filter(|r| !r.draft)
        .map(|r| ReleaseJson {
            tag: r.tag_name,
            published_at: r
                .published_at
                .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
                .map(|t| t.timestamp_millis()),
            prerelease: r.prerelease,
            assets: r
                .assets
                .into_iter()
                .filter_map(|a| {
                    asset_kind(&a.name).map(|kind| AssetJson {
                        name: a.name,
                        kind,
                        downloads: a.download_count,
                    })
                })
                .collect(),
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------------------------
// Overview
// ---------------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct OverviewQuery {
    pub days: Option<u32>,
}

/// One UTC day of the period.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DayJson {
    pub day: String,
    pub views: i64,
    pub visitors: i64,
    pub downloads: i64,
    pub signups: i64,
}

#[derive(Debug, Default, Serialize)]
pub struct SiteJson {
    pub views: i64,
    pub visitors: i64,
    pub downloads: i64,
    /// Views per page.
    pub pages: BTreeMap<String, i64>,
    /// Download clicks per operating system.
    pub download_os: BTreeMap<String, i64>,
}

#[derive(Debug, Serialize)]
pub struct UsersJson {
    pub total: i64,
    /// Accounts created in the period.
    pub new: i64,
    /// Accounts that used the server in the last 1, 7 and 30 days (any of their devices).
    pub active_1d: i64,
    pub active_7d: i64,
    pub active_30d: i64,
    /// Signed-in devices (sessions not signed out).
    pub devices: i64,
    pub projects: i64,
    /// Synced records that are not deleted: personal and project ones.
    pub records: i64,
}

#[derive(Debug, Serialize)]
pub struct OverviewJson {
    pub days: u32,
    pub from: String,
    pub to: String,
    /// Milliseconds since the Unix epoch.
    pub generated_at: i64,
    pub series: Vec<DayJson>,
    pub site: SiteJson,
    pub users: UsersJson,
    /// `None` when `STATS_GITHUB_REPO` is `none`.
    pub github: Option<GithubJson>,
}

/// `GET /v1/admin/overview?days=30`.
pub async fn overview(
    State(state): State<AppState>,
    _session: AdminSession,
    ApiQuery(query): ApiQuery<OverviewQuery>,
) -> Result<Json<OverviewJson>, ApiError> {
    let days = query.days.unwrap_or(30);
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(ApiError::field(
            "days",
            format!("days must be between 1 and {MAX_DAYS}."),
        ));
    }
    let today = Utc::now().date_naive();
    let from = today - Duration::days(i64::from(days) - 1);

    let mut series: Vec<DayJson> = from
        .iter_days()
        .take(days as usize)
        .map(|day| DayJson {
            day: day.to_string(),
            ..DayJson::default()
        })
        .collect();
    let index = |day: NaiveDate| usize::try_from((day - from).num_days()).ok();

    let mut site = SiteJson::default();
    let counts: Vec<(NaiveDate, String, String, i64)> = sqlx::query_as(
        "SELECT day, metric, key, count FROM site_daily_counts WHERE day >= $1 AND day <= $2",
    )
    .bind(from)
    .bind(today)
    .fetch_all(&state.pool)
    .await?;
    for (day, metric, key, count) in counts {
        let Some(entry) = index(day).and_then(|i| series.get_mut(i)) else {
            continue;
        };
        match metric.as_str() {
            "view" => {
                entry.views += count;
                site.views += count;
                *site.pages.entry(key).or_default() += count;
            }
            "visitor" => {
                entry.visitors += count;
                site.visitors += count;
            }
            "download" => {
                entry.downloads += count;
                site.downloads += count;
                *site.download_os.entry(key).or_default() += count;
            }
            _ => {}
        }
    }

    let signups: Vec<(NaiveDate, i64)> = sqlx::query_as(
        "SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*) FROM users \
         WHERE created_at >= ($1::date)::timestamp AT TIME ZONE 'UTC' GROUP BY 1",
    )
    .bind(from)
    .fetch_all(&state.pool)
    .await?;
    let mut new = 0;
    for (day, count) in signups {
        if let Some(entry) = index(day).and_then(|i| series.get_mut(i)) {
            entry.signups += count;
            new += count;
        }
    }

    let row = sqlx::query(
        "SELECT \
           (SELECT count(*) FROM users) AS total, \
           (SELECT count(DISTINCT user_id) FROM sessions WHERE last_seen_at > now() - interval '1 day') AS active_1d, \
           (SELECT count(DISTINCT user_id) FROM sessions WHERE last_seen_at > now() - interval '7 days') AS active_7d, \
           (SELECT count(DISTINCT user_id) FROM sessions WHERE last_seen_at > now() - interval '30 days') AS active_30d, \
           (SELECT count(*) FROM sessions WHERE revoked_at IS NULL) AS devices, \
           (SELECT count(*) FROM projects) AS projects, \
           (SELECT count(*) FROM records WHERE NOT deleted) \
             + (SELECT count(*) FROM project_records WHERE NOT deleted) AS records",
    )
    .fetch_one(&state.pool)
    .await?;
    let users = UsersJson {
        total: row.try_get("total")?,
        new,
        active_1d: row.try_get("active_1d")?,
        active_7d: row.try_get("active_7d")?,
        active_30d: row.try_get("active_30d")?,
        devices: row.try_get("devices")?,
        projects: row.try_get("projects")?,
        records: row.try_get("records")?,
    };

    let github = match &state.config.stats_github_repo {
        Some(repo) => Some(state.github.get(&state.http, repo).await),
        None => None,
    };

    Ok(Json(OverviewJson {
        days,
        from: from.to_string(),
        to: today.to_string(),
        generated_at: Utc::now().timestamp_millis(),
        series,
        site,
        users,
        github,
    }))
}

// ---------------------------------------------------------------------------------------------------------------
// Accounts
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct UserRowJson {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    /// The last time any of its devices used the server (ms); `None` when it never did.
    pub last_seen_at: Option<i64>,
    /// Signed-in devices.
    pub devices: i64,
    /// Its personal synced records that are not deleted.
    pub records: i64,
    /// Projects it owns or is a member of.
    pub projects: i64,
}

#[derive(Debug, Serialize)]
pub struct UsersListJson {
    pub total: i64,
    pub users: Vec<UserRowJson>,
}

/// `GET /v1/admin/users`: at most [`USERS_LIMIT`] accounts, most recently active first.
pub async fn users(
    State(state): State<AppState>,
    _session: AdminSession,
) -> Result<Json<UsersListJson>, ApiError> {
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&state.pool)
        .await?;
    let rows = sqlx::query(
        "SELECT u.id, u.email, u.name, u.created_at, s.last_seen, COALESCE(s.devices, 0) AS devices, \
           (SELECT count(*) FROM records r WHERE r.user_id = u.id AND NOT r.deleted) AS records, \
           (SELECT count(*) FROM project_members m WHERE m.user_id = u.id) AS projects \
         FROM users u \
         LEFT JOIN LATERAL ( \
           SELECT max(last_seen_at) AS last_seen, count(*) FILTER (WHERE revoked_at IS NULL) AS devices \
           FROM sessions WHERE user_id = u.id \
         ) s ON true \
         ORDER BY s.last_seen DESC NULLS LAST, u.created_at DESC \
         LIMIT $1",
    )
    .bind(USERS_LIMIT)
    .fetch_all(&state.pool)
    .await?;
    let users = rows
        .iter()
        .map(|row| -> Result<UserRowJson, sqlx::Error> {
            Ok(UserRowJson {
                id: row.try_get("id")?,
                email: row.try_get("email")?,
                name: row.try_get("name")?,
                created_at: row
                    .try_get::<DateTime<Utc>, _>("created_at")?
                    .timestamp_millis(),
                last_seen_at: row
                    .try_get::<Option<DateTime<Utc>>, _>("last_seen")?
                    .map(|t| t.timestamp_millis()),
                devices: row.try_get("devices")?,
                records: row.try_get("records")?,
                projects: row.try_get("projects")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(UsersListJson { total, users }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        assert_eq!(normalize_username(" ThuongNM "), Some("thuongnm".into()));
        assert_eq!(normalize_username("a.b_c-1"), Some("a.b_c-1".into()));
        for bad in ["ab", "", "with space", "ünï", "a/b", &"x".repeat(65)] {
            assert_eq!(normalize_username(bad), None, "{bad}");
        }
    }

    #[test]
    fn new_passwords() {
        assert!(check_new_password("1234567").is_err());
        assert!(check_new_password("        ").is_err());
        assert!(check_new_password(&"x".repeat(PASSWORD_MAX_CHARS + 1)).is_err());
        assert!(check_new_password("correct horse").is_ok());
        // Characters, not bytes.
        assert!(check_new_password("mậtkhẩu").is_err());
        assert!(check_new_password("mậtkhẩu!").is_ok());
    }

    #[test]
    fn passwords_hash_and_verify() {
        let hash = hash_password("correct horse").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert_ne!(hash, hash_password("correct horse").unwrap(), "salted");
        assert!(verify_password("correct horse", &hash));
        assert!(!verify_password("correct horse!", &hash));
        assert!(!verify_password("correct horse", "not a hash"));
        assert!(!verify_password("x", &DUMMY_HASH));
    }

    #[test]
    fn session_cookie() {
        let mut headers = HeaderMap::new();
        assert_eq!(cookie_token(&headers), None);
        headers.insert(
            COOKIE_HEADER,
            HeaderValue::from_static("other=1; wd_admin=abc_DEF-123; x=y"),
        );
        assert_eq!(cookie_token(&headers), Some("abc_DEF-123"));
        headers.insert(COOKIE_HEADER, HeaderValue::from_static("wd_admin="));
        assert_eq!(cookie_token(&headers), None);
        headers.insert(COOKIE_HEADER, HeaderValue::from_static("wd_adminx=abc"));
        assert_eq!(cookie_token(&headers), None);

        let set = cookie_header("tok", 43200, true);
        assert_eq!(
            set.to_str().unwrap(),
            "wd_admin=tok; Path=/v1/admin; Max-Age=43200; HttpOnly; SameSite=Strict; Secure"
        );
        let clear = cookie_header("", 0, false);
        assert_eq!(
            clear.to_str().unwrap(),
            "wd_admin=; Path=/v1/admin; Max-Age=0; HttpOnly; SameSite=Strict"
        );
    }

    #[test]
    fn release_files() {
        assert_eq!(
            asset_kind("Workdesk-windows-x64-setup.exe"),
            Some("windows")
        );
        assert_eq!(asset_kind("Workdesk-windows-x64-setup.exe.sig"), None);
        assert_eq!(asset_kind("Workdesk-macos-universal.dmg"), Some("macos"));
        assert_eq!(
            asset_kind("Workdesk-macos-universal.app.tar.gz"),
            Some("macos_update")
        );
        assert_eq!(asset_kind("Workdesk-linux-x86_64.AppImage"), Some("linux"));
        assert_eq!(asset_kind("latest.json"), Some("feed"));
        assert_eq!(asset_kind("notes.txt"), Some("other"));
    }
}
