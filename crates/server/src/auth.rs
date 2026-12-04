//! `/v1/auth/*` except Google: sessions, refresh-token rotation with reuse detection, logout, me. Every answer that
//! holds the signed-in user ([`UserJson`]: Tokens, `GET /v1/auth/me`, `/v1/me/avatar`) gives its avatar.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgConnection, PgRow};
use sqlx::{Executor, Postgres, Row};
use uuid::Uuid;

use crate::error::ApiError;
use crate::extract::{ApiJson, AuthUser, ClientIp};
use crate::security::{
    hash_token, random_token, Limited, ACCESS_TOKEN_TTL_SECS, REFRESH_TOKEN_TTL_DAYS,
};
use crate::state::AppState;

/// Longest `device_id` stored with a session, in characters.
pub const DEVICE_ID_MAX_CHARS: usize = 64;
/// Longest `device_name` stored with a session, in characters.
pub const DEVICE_NAME_MAX_CHARS: usize = 100;
/// Longest account name kept from the identity provider, in characters.
pub const NAME_MAX_CHARS: usize = 100;

// ---------------------------------------------------------------------------------------------------------------
// Wire objects
// ---------------------------------------------------------------------------------------------------------------

/// `User`.
#[derive(Debug, Clone, Serialize)]
pub struct UserJson {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub workspace_id: Uuid,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    /// The account's avatar, a `data:image/(png|jpeg|webp);base64,…` URL, or `""` for none: the uploaded one, else
    /// its Google picture ([`crate::avatar`]).
    pub avatar: String,
    /// Whether `avatar` is one the account uploaded (`DELETE /v1/me/avatar` goes back to Google's).
    pub avatar_custom: bool,
}

#[derive(Debug, Serialize)]
pub struct UserEnvelope {
    pub user: UserJson,
}

/// `Tokens`.
#[derive(Serialize)]
pub struct TokensJson {
    pub user: UserJson,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    pub session_id: Uuid,
}

// ---------------------------------------------------------------------------------------------------------------
// Rows & helpers
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct UserRow {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub workspace_id: Uuid,
    pub created_at: DateTime<Utc>,
    /// The Google picture as a `data:` URL, `''` = none.
    pub google_avatar: String,
    /// The uploaded avatar as a `data:` URL, `''` = none.
    pub custom_avatar: String,
}

impl UserRow {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(UserRow {
            id: row.try_get("id")?,
            email: row.try_get("email")?,
            name: row.try_get("name")?,
            workspace_id: row.try_get("workspace_id")?,
            created_at: row.try_get("created_at")?,
            google_avatar: row.try_get("google_avatar")?,
            custom_avatar: row.try_get("custom_avatar")?,
        })
    }

    /// The avatar shown: the uploaded one, else Google's.
    pub fn avatar(&self) -> &str {
        if self.custom_avatar.is_empty() {
            &self.google_avatar
        } else {
            &self.custom_avatar
        }
    }

    pub fn to_json(&self) -> UserJson {
        UserJson {
            id: self.id,
            email: self.email.clone(),
            name: self.name.clone(),
            workspace_id: self.workspace_id,
            created_at: self.created_at.timestamp_millis(),
            avatar: self.avatar().to_string(),
            avatar_custom: !self.custom_avatar.is_empty(),
        }
    }
}

pub(crate) async fn fetch_user<'e, E>(
    executor: E,
    user_id: Uuid,
) -> Result<Option<UserRow>, ApiError>
where
    E: Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(
        "SELECT id, email, name, workspace_id, created_at, google_avatar, custom_avatar FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(executor)
    .await?;
    Ok(row.as_ref().map(UserRow::from_row).transpose()?)
}

/// Creates a session (= one sign-in on one device) and returns its id.
pub(crate) async fn create_session(
    conn: &mut PgConnection,
    user_id: Uuid,
    device_id: &str,
    device_name: &str,
) -> Result<Uuid, ApiError> {
    let session_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sessions (id, user_id, device_id, device_name) VALUES ($1, $2, $3, $4)",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(device_id)
    .bind(device_name)
    .execute(&mut *conn)
    .await?;
    Ok(session_id)
}

/// Issues a refresh token for `session_id` (stored hashed, [`REFRESH_TOKEN_TTL_DAYS`]).
pub(crate) async fn insert_refresh_token(
    conn: &mut PgConnection,
    session_id: Uuid,
) -> Result<String, ApiError> {
    let token = random_token();
    sqlx::query(
        "INSERT INTO refresh_tokens (token_hash, session_id, expires_at) VALUES ($1, $2, $3)",
    )
    .bind(hash_token(&token))
    .bind(session_id)
    .bind(Utc::now() + Duration::days(REFRESH_TOKEN_TTL_DAYS))
    .execute(&mut *conn)
    .await?;
    Ok(token)
}

pub(crate) fn tokens_json(
    state: &AppState,
    user: &UserRow,
    session_id: Uuid,
    refresh_token: String,
) -> Result<Json<TokensJson>, ApiError> {
    Ok(Json(TokensJson {
        user: user.to_json(),
        access_token: state.jwt.issue(user.id, session_id)?,
        refresh_token,
        expires_in: ACCESS_TOKEN_TTL_SECS,
        session_id,
    }))
}

// ---------------------------------------------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct RefreshBody {
    refresh_token: String,
}

/// `POST /v1/auth/refresh {refresh_token}` → `200 Tokens` with a new refresh token (the old one is rotated).
/// A rotated token presented again revokes the session → `401 token_reused`.
pub async fn refresh(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(body): ApiJson<RefreshBody>,
) -> Result<Json<TokensJson>, ApiError> {
    state.limiters.check(Limited::Refresh, &ip)?;
    let token_hash = hash_token(body.refresh_token.trim());
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT rt.session_id, rt.expires_at, rt.rotated_at, s.user_id, s.revoked_at \
         FROM refresh_tokens rt JOIN sessions s ON s.id = rt.session_id \
         WHERE rt.token_hash = $1 FOR UPDATE OF rt, s",
    )
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::InvalidToken)?;
    let session_id: Uuid = row.try_get("session_id")?;
    let expires_at: DateTime<Utc> = row.try_get("expires_at")?;
    let rotated_at: Option<DateTime<Utc>> = row.try_get("rotated_at")?;
    let user_id: Uuid = row.try_get("user_id")?;
    let revoked_at: Option<DateTime<Utc>> = row.try_get("revoked_at")?;

    if revoked_at.is_some() || expires_at <= Utc::now() {
        return Err(ApiError::InvalidToken);
    }
    if rotated_at.is_some() {
        sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL")
            .bind(session_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        tracing::warn!(user_id = %user_id, session_id = %session_id, "refresh token reused; session revoked");
        return Err(ApiError::TokenReused);
    }

    sqlx::query("UPDATE refresh_tokens SET rotated_at = now() WHERE token_hash = $1")
        .bind(&token_hash)
        .execute(&mut *tx)
        .await?;
    let refresh_token = insert_refresh_token(&mut tx, session_id).await?;
    sqlx::query("UPDATE sessions SET last_seen_at = now() WHERE id = $1")
        .bind(session_id)
        .execute(&mut *tx)
        .await?;
    let user = fetch_user(&mut *tx, user_id)
        .await?
        .ok_or(ApiError::InvalidToken)?;
    tx.commit().await?;
    tokens_json(&state, &user, session_id, refresh_token)
}

/// `POST /v1/auth/logout` (Bearer) → `204`; revokes the current session, so its access and refresh tokens stop
/// working at once.
pub async fn logout(State(state): State<AppState>, auth: AuthUser) -> Result<StatusCode, ApiError> {
    sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
    )
    .bind(auth.session_id)
    .bind(auth.user_id)
    .execute(&state.pool)
    .await?;
    tracing::info!(user_id = %auth.user_id, session_id = %auth.session_id, "logout");
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /v1/auth/me` (Bearer) → `200 {"user": User}`.
pub async fn me(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<UserEnvelope>, ApiError> {
    let user = fetch_user(&state.pool, auth.user_id)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    Ok(Json(UserEnvelope {
        user: user.to_json(),
    }))
}
