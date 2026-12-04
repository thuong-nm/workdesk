//! "Sign in with Google", run by the server so the Google client secret never leaves it
//! (docs/sync-protocol.md → Sign in with Google):
//!
//! 1. The app listens on `http://127.0.0.1:<port>/…`, creates `state` and a PKCE pair and opens the browser at
//!    `GET /v1/auth/google/start?redirect_uri&state&code_challenge&code_challenge_method=S256`.
//! 2. The server stores a *flow* (10 minutes, single use) and redirects to Google with its own `state`, `nonce` and
//!    PKCE challenge.
//! 3. Google redirects to `GET /v1/auth/google/callback`; the server exchanges the code at Google's token endpoint,
//!    checks the ID token (`iss`, `aud`, `exp`, `nonce`, `email_verified`), finds the user by Google `sub` (or
//!    creates one; never by email) and redirects the browser to the app with a one-time `code` (2 minutes, single
//!    use, bound to the app's challenge). The account's picture (the optional `picture` claim) is fetched on the side
//!    ([`crate::avatar::after_google_sign_in`]).
//! 4. The app posts `{code, code_verifier, device_id, device_name}` to `POST /v1/auth/google/exchange` → Tokens.
//!
//! The ID token comes straight from Google's token endpoint over TLS, so its signature is not re-checked
//! (OpenID Connect Core §3.1.3.7).

use std::collections::{BTreeMap, HashMap};

use axum::extract::{RawQuery, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::postgres::PgConnection;
use sqlx::Row;
use url::Url;
use uuid::Uuid;

use crate::auth::{
    create_session, fetch_user, insert_refresh_token, tokens_json, TokensJson, UserRow,
    DEVICE_ID_MAX_CHARS, DEVICE_NAME_MAX_CHARS, NAME_MAX_CHARS,
};
use crate::config::GoogleConfig;
use crate::error::ApiError;
use crate::extract::{ApiJson, ClientIp};
use crate::security::{hash_token, random_token, Limited};
use crate::state::AppState;
use crate::web::message_page;

pub use crate::security::pkce_challenge;

/// Provider name (in `/v1/auth/providers` and `user_identities.provider`).
pub const GOOGLE: &str = "google";
/// Lifetime of a sign-in flow (start → callback).
pub const FLOW_TTL_MINUTES: i64 = 10;
/// Lifetime of the one-time code handed to the app (callback → exchange).
pub const CODE_TTL_SECS: i64 = 120;

/// `?error=` values of the redirect to the app.
pub const ERR_ACCESS_DENIED: &str = "access_denied";
pub const ERR_EMAIL_NOT_VERIFIED: &str = "email_not_verified";
pub const ERR_PROVIDER: &str = "provider_error";

#[derive(Debug, Serialize)]
pub struct ProvidersJson {
    pub providers: Vec<&'static str>,
}

/// `GET /v1/auth/providers` → `{"providers": ["google"]}`, or `[]` when Google is not configured.
pub async fn providers(State(state): State<AppState>) -> Json<ProvidersJson> {
    let providers = if state.config.google.is_some() {
        vec![GOOGLE]
    } else {
        Vec::new()
    };
    Json(ProvidersJson { providers })
}

// ---------------------------------------------------------------------------------------------------------------
// Input checks
// ---------------------------------------------------------------------------------------------------------------

fn unreserved(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// The app's redirect URI: `http://127.0.0.1:<port>/…`, `http://localhost:<port>/…` or `http://[::1]:<port>/…`
/// with an explicit port and no query, fragment or user info — so the one-time code can only reach a program on
/// the user's own machine.
pub fn valid_app_redirect(uri: &str) -> Option<Url> {
    let url = Url::parse(uri).ok()?;
    let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    (url.scheme() == "http"
        && loopback
        && url.port().is_some_and(|p| p != 0)
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

/// The app's `state`: 8–128 characters `[A-Za-z0-9-._~]`.
pub fn valid_app_state(state: &str) -> bool {
    (8..=128).contains(&state.len()) && unreserved(state)
}

/// A S256 `code_challenge`: base64url without padding of 32 bytes (43 characters).
pub fn valid_challenge(challenge: &str) -> bool {
    challenge.len() == 43
        && challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// A PKCE `code_verifier`: 43–128 characters `[A-Za-z0-9-._~]` (RFC 7636).
pub fn valid_verifier(verifier: &str) -> bool {
    (43..=128).contains(&verifier.len()) && unreserved(verifier)
}

// ---------------------------------------------------------------------------------------------------------------
// Responses
// ---------------------------------------------------------------------------------------------------------------

fn redirect(location: &str) -> Response {
    let mut response = StatusCode::FOUND.into_response();
    let headers = response.headers_mut();
    if let Ok(v) = HeaderValue::from_str(location) {
        headers.insert(header::LOCATION, v);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn app_redirect(uri: &str, params: &[(&str, &str)]) -> Response {
    match Url::parse(uri) {
        Ok(mut url) => {
            url.query_pairs_mut().extend_pairs(params);
            redirect(url.as_str())
        }
        Err(_) => expired_page(),
    }
}

fn google_off_page() -> Response {
    message_page(
        StatusCode::NOT_FOUND,
        "Google sign-in is not available",
        "This Workdesk server does not have Google sign-in configured.",
    )
}

fn invalid_start_page() -> Response {
    message_page(
        StatusCode::BAD_REQUEST,
        "Invalid sign-in request",
        "This sign-in link is not valid. Start the sign-in again from Workdesk.",
    )
}

fn expired_page() -> Response {
    message_page(
        StatusCode::BAD_REQUEST,
        "Sign-in expired",
        "This sign-in is invalid, was already used or has expired. Start the sign-in again from Workdesk.",
    )
}

/// The query parameters of a browser request, parsed leniently (a malformed query never turns into a JSON error;
/// the handler answers its HTML page). The last value of a repeated key wins.
fn query_params(query: Option<&str>) -> HashMap<String, String> {
    url::form_urlencoded::parse(query.unwrap_or("").as_bytes())
        .into_owned()
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// GET /google/start
// ---------------------------------------------------------------------------------------------------------------

/// `GET /v1/auth/google/start?redirect_uri&state&code_challenge&code_challenge_method=S256` → `302` to Google.
pub async fn google_start(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    RawQuery(query): RawQuery,
) -> Response {
    let params = query_params(query.as_deref());
    let Some(google) = state.config.google.clone() else {
        return google_off_page();
    };
    if let Err(err) = state.limiters.check(Limited::GoogleStart, &ip) {
        return err.into_response();
    }
    let get = |k: &str| params.get(k).map(String::as_str).unwrap_or("");
    let (app_state, challenge) = (get("state"), get("code_challenge"));
    let redirect_uri = valid_app_redirect(get("redirect_uri"));
    let (Some(redirect_uri), true, true, "S256") = (
        redirect_uri,
        valid_app_state(app_state),
        valid_challenge(challenge),
        get("code_challenge_method"),
    ) else {
        return invalid_start_page();
    };

    let flow_state = random_token();
    let verifier = random_token();
    let nonce = random_token();
    let inserted = sqlx::query(
        "INSERT INTO oauth_flows (state_hash, provider, provider_verifier, nonce, app_redirect_uri, app_state, \
         app_challenge, expires_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(hash_token(&flow_state))
    .bind(GOOGLE)
    .bind(&verifier)
    .bind(&nonce)
    .bind(redirect_uri.as_str())
    .bind(app_state)
    .bind(challenge)
    .bind(Utc::now() + Duration::minutes(FLOW_TTL_MINUTES))
    .execute(&state.pool)
    .await;
    if let Err(err) = inserted {
        return ApiError::from(err).into_response();
    }

    let Ok(mut url) = Url::parse(&google.auth_url) else {
        return ApiError::internal("google: invalid authorization URL").into_response();
    };
    url.query_pairs_mut()
        .append_pair("client_id", &google.client_id)
        .append_pair("redirect_uri", &state.config.google_redirect_uri())
        .append_pair("response_type", "code")
        .append_pair("scope", "openid email profile")
        .append_pair("state", &flow_state)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &pkce_challenge(&verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");
    redirect(url.as_str())
}

// ---------------------------------------------------------------------------------------------------------------
// ID token
// ---------------------------------------------------------------------------------------------------------------

/// The identity read from Google's ID token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleIdentity {
    pub subject: String,
    pub email: String,
    pub email_verified: bool,
    pub name: String,
    /// The `picture` claim (the account's picture URL), when there is one; fetched after the sign-in
    /// ([`crate::avatar::after_google_sign_in`]).
    pub picture: Option<String>,
}

/// Longest `picture` claim kept, in bytes.
pub const PICTURE_CLAIM_MAX_BYTES: usize = 2048;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdTokenError {
    #[error("malformed ID token")]
    Malformed,
    #[error("ID token claim check failed: {0}")]
    Claim(&'static str),
}

/// Trim + lowercase.
pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Pragmatic shape check: `local@domain.tld`, no whitespace or control characters, sane lengths.
pub fn is_valid_email(email: &str) -> bool {
    if email.is_empty()
        || email.len() > 254
        || email.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}

/// Decodes the ID token's payload and checks `iss` (one of `google.issuers`), `aud` (= the client id), `exp`
/// (after `now_secs`), `nonce` (= the flow's), `sub` and `email`. `email_verified` is returned, not checked.
pub fn parse_id_token(
    id_token: &str,
    google: &GoogleConfig,
    nonce: &str,
    now_secs: i64,
) -> Result<GoogleIdentity, IdTokenError> {
    let payload = id_token.split('.').nth(1).ok_or(IdTokenError::Malformed)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| IdTokenError::Malformed)?;
    let claims: Value = serde_json::from_slice(&bytes).map_err(|_| IdTokenError::Malformed)?;
    if !claims.is_object() {
        return Err(IdTokenError::Malformed);
    }
    let iss = claims["iss"].as_str().unwrap_or("");
    if !google.issuers.iter().any(|i| i == iss) {
        return Err(IdTokenError::Claim("iss"));
    }
    let aud_ok = match &claims["aud"] {
        Value::String(a) => *a == google.client_id,
        Value::Array(list) => list
            .iter()
            .any(|a| a.as_str() == Some(google.client_id.as_str())),
        _ => false,
    };
    if !aud_ok {
        return Err(IdTokenError::Claim("aud"));
    }
    let exp = claims["exp"]
        .as_i64()
        .or_else(|| claims["exp"].as_f64().map(|f| f as i64))
        .unwrap_or(0);
    if exp <= now_secs {
        return Err(IdTokenError::Claim("exp"));
    }
    if claims["nonce"].as_str() != Some(nonce) {
        return Err(IdTokenError::Claim("nonce"));
    }
    let subject = claims["sub"].as_str().unwrap_or("").to_string();
    if subject.is_empty() || subject.len() > 255 || subject.contains('\0') {
        return Err(IdTokenError::Claim("sub"));
    }
    let email = normalize_email(claims["email"].as_str().unwrap_or(""));
    if !is_valid_email(&email) {
        return Err(IdTokenError::Claim("email"));
    }
    let email_verified = match &claims["email_verified"] {
        Value::Bool(b) => *b,
        Value::String(s) => s.eq_ignore_ascii_case("true"),
        _ => false,
    };
    let name = claims["name"]
        .as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_MAX_CHARS)
        .collect();
    let picture = claims["picture"]
        .as_str()
        .map(str::trim)
        .filter(|p| !p.is_empty() && p.len() <= PICTURE_CLAIM_MAX_BYTES)
        .map(str::to_string);
    Ok(GoogleIdentity {
        subject,
        email,
        email_verified,
        name,
        picture,
    })
}

/// Exchanges Google's authorization code at the token endpoint and checks the returned ID token. The error is a
/// reason for the log: it never contains a code, a token or the client secret.
async fn google_identity(
    state: &AppState,
    google: &GoogleConfig,
    code: &str,
    verifier: &str,
    nonce: &str,
) -> Result<GoogleIdentity, String> {
    let redirect_uri = state.config.google_redirect_uri();
    let response = state
        .http
        .post(&google.token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", google.client_id.as_str()),
            ("client_secret", google.client_secret.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|e| format!("token request failed: {}", e.without_url()))?;
    let status = response.status();
    let body: Value = response
        .json()
        .await
        .map_err(|_| format!("token response is not JSON (HTTP {status})"))?;
    if !status.is_success() {
        // Google's error code only (e.g. invalid_grant), never the request.
        let code = body["error"].as_str().unwrap_or("unknown");
        let code: String = code.chars().take(64).filter(|c| !c.is_control()).collect();
        return Err(format!("token endpoint answered HTTP {status} ({code})"));
    }
    let id_token = body["id_token"]
        .as_str()
        .ok_or("token response has no id_token")?;
    parse_id_token(id_token, google, nonce, Utc::now().timestamp()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------------------------
// Accounts
// ---------------------------------------------------------------------------------------------------------------

/// The user linked to the Google `sub`, else a new user with a new `workspace_id`. Accounts are matched by `sub`
/// only, never by email: an organisation can give an address to someone else (who then has a new `sub`), and that
/// person must get an account of their own, not the previous owner's data. The stored email follows the Google
/// account's current address on every sign-in. Runs inside the caller's transaction.
pub(crate) async fn upsert_google_user(
    conn: &mut PgConnection,
    identity: &GoogleIdentity,
) -> Result<UserRow, ApiError> {
    let linked: Option<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM user_identities WHERE provider = $1 AND subject = $2",
    )
    .bind(GOOGLE)
    .bind(&identity.subject)
    .fetch_optional(&mut *conn)
    .await?;

    let user_id = match linked {
        Some(user_id) => {
            sqlx::query(
                "UPDATE user_identities SET email = $3 \
                 WHERE provider = $1 AND subject = $2 AND email <> $3",
            )
            .bind(GOOGLE)
            .bind(&identity.subject)
            .bind(&identity.email)
            .execute(&mut *conn)
            .await?;
            sqlx::query(
                "UPDATE users SET email = $2, updated_at = now() WHERE id = $1 AND email <> $2",
            )
            .bind(user_id)
            .bind(&identity.email)
            .execute(&mut *conn)
            .await?;
            user_id
        }
        None => {
            let new_id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO users (id, email, name, workspace_id) VALUES ($1, $2, $3, $4)",
            )
            .bind(new_id)
            .bind(&identity.email)
            .bind(&identity.name)
            .bind(Uuid::new_v4())
            .execute(&mut *conn)
            .await?;
            // A concurrent first sign-in of the same Google account may link it first (the insert then waits for
            // that transaction and does nothing): follow that link and drop the user created here.
            let linked_now: Option<Uuid> = sqlx::query_scalar(
                "INSERT INTO user_identities (provider, subject, user_id, email) VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (provider, subject) DO NOTHING RETURNING user_id",
            )
            .bind(GOOGLE)
            .bind(&identity.subject)
            .bind(new_id)
            .bind(&identity.email)
            .fetch_optional(&mut *conn)
            .await?;
            match linked_now {
                Some(user_id) => {
                    tracing::info!(%user_id, "account created with google");
                    user_id
                }
                None => {
                    sqlx::query("DELETE FROM users WHERE id = $1")
                        .bind(new_id)
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query_scalar(
                        "SELECT user_id FROM user_identities WHERE provider = $1 AND subject = $2",
                    )
                    .bind(GOOGLE)
                    .bind(&identity.subject)
                    .fetch_one(&mut *conn)
                    .await?
                }
            }
        }
    };
    if !identity.name.is_empty() {
        sqlx::query("UPDATE users SET name = $2, updated_at = now() WHERE id = $1 AND name = ''")
            .bind(user_id)
            .bind(&identity.name)
            .execute(&mut *conn)
            .await?;
    }
    fetch_user(&mut *conn, user_id)
        .await?
        .ok_or_else(|| ApiError::internal("google: linked account is missing"))
}

// ---------------------------------------------------------------------------------------------------------------
// GET /google/callback
// ---------------------------------------------------------------------------------------------------------------

/// `GET /v1/auth/google/callback?code&state` (or `?error&state`) → `302` to the app's redirect URI with
/// `code` + `state`, or `error` + `state`; `400` page for an unknown / used / expired flow.
pub async fn google_callback(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    RawQuery(query): RawQuery,
) -> Response {
    let params = query_params(query.as_deref());
    let Some(google) = state.config.google.clone() else {
        return google_off_page();
    };
    if let Err(err) = state.limiters.check(Limited::GoogleCallback, &ip) {
        return err.into_response();
    }
    let Some(flow_state) = params.get("state").filter(|s| !s.is_empty()) else {
        return expired_page();
    };
    // Claim the flow: single use, 10 minutes.
    let flow = sqlx::query(
        "UPDATE oauth_flows SET callback_at = now() \
         WHERE state_hash = $1 AND provider = $2 AND callback_at IS NULL AND expires_at > now() \
         RETURNING provider_verifier, nonce, app_redirect_uri, app_state",
    )
    .bind(hash_token(flow_state))
    .bind(GOOGLE)
    .fetch_optional(&state.pool)
    .await;
    let row = match flow {
        Ok(Some(row)) => row,
        Ok(None) => return expired_page(),
        Err(err) => return ApiError::from(err).into_response(),
    };
    let (Ok(verifier), Ok(nonce), Ok(app_uri), Ok(app_state)) = (
        row.try_get::<String, _>("provider_verifier"),
        row.try_get::<String, _>("nonce"),
        row.try_get::<String, _>("app_redirect_uri"),
        row.try_get::<String, _>("app_state"),
    ) else {
        return ApiError::internal("oauth flow row").into_response();
    };
    let fail = |error: &str| app_redirect(&app_uri, &[("error", error), ("state", &app_state)]);

    if let Some(error) = params.get("error") {
        // `access_denied`: the user cancelled on Google's page; anything else is a refused request.
        return fail(if error == "access_denied" {
            ERR_ACCESS_DENIED
        } else {
            ERR_PROVIDER
        });
    }
    let Some(code) = params.get("code").filter(|c| !c.is_empty()) else {
        return fail(ERR_PROVIDER);
    };
    let identity = match google_identity(&state, &google, code, &verifier, &nonce).await {
        Ok(identity) => identity,
        Err(reason) => {
            tracing::warn!(%reason, "google sign-in failed");
            return fail(ERR_PROVIDER);
        }
    };
    if !identity.email_verified {
        return fail(ERR_EMAIL_NOT_VERIFIED);
    }

    let one_time_code = random_token();
    let stored: Result<Uuid, ApiError> = async {
        let mut tx = state.pool.begin().await?;
        let user = upsert_google_user(&mut tx, &identity).await?;
        sqlx::query(
            "UPDATE oauth_flows SET user_id = $2, code_hash = $3, code_expires_at = $4 WHERE state_hash = $1",
        )
        .bind(hash_token(flow_state))
        .bind(user.id)
        .bind(hash_token(&one_time_code))
        .bind(Utc::now() + Duration::seconds(CODE_TTL_SECS))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(user.id)
    }
    .await;
    match stored {
        Ok(user_id) => {
            // The account's picture is fetched on the side: the sign-in neither waits for it nor fails with it.
            tokio::spawn(crate::avatar::after_google_sign_in(
                state.clone(),
                user_id,
                identity.picture.clone(),
            ));
            app_redirect(&app_uri, &[("code", &one_time_code), ("state", &app_state)])
        }
        Err(err) => {
            tracing::error!(error = %err, "google sign-in: account lookup failed");
            fail(ERR_PROVIDER)
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// POST /google/exchange
// ---------------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ExchangeBody {
    code: String,
    code_verifier: String,
    #[serde(default)]
    device_id: Option<String>,
    #[serde(default)]
    device_name: Option<String>,
}

/// A device field: trimmed, at most `max` characters, no control characters.
fn device_field(
    name: &str,
    value: Option<String>,
    max: usize,
    fields: &mut BTreeMap<String, String>,
) -> String {
    let value = value.unwrap_or_default().trim().to_string();
    if value.chars().count() > max || value.chars().any(char::is_control) {
        fields.insert(
            name.to_string(),
            format!("{name} must be at most {max} characters, without control characters."),
        );
    }
    value
}

/// `POST /v1/auth/google/exchange {code, code_verifier, device_id, device_name}` → `200 Tokens` (a new session).
/// `401 invalid_token` when the code is unknown, used or expired, or the verifier does not match; the code is
/// burnt either way.
pub async fn google_exchange(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(body): ApiJson<ExchangeBody>,
) -> Result<Json<TokensJson>, ApiError> {
    if state.config.google.is_none() {
        return Err(ApiError::NotFound);
    }
    state.limiters.check(Limited::GoogleExchange, &ip)?;
    let mut fields = BTreeMap::new();
    if !valid_verifier(&body.code_verifier) {
        fields.insert(
            "code_verifier".to_string(),
            "code_verifier must be 43–128 characters of A–Z, a–z, 0–9, '-', '.', '_' or '~'."
                .to_string(),
        );
    }
    let device_id = device_field(
        "device_id",
        body.device_id,
        DEVICE_ID_MAX_CHARS,
        &mut fields,
    );
    let device_name = device_field(
        "device_name",
        body.device_name,
        DEVICE_NAME_MAX_CHARS,
        &mut fields,
    );
    if !fields.is_empty() {
        return Err(ApiError::Validation(fields));
    }

    let code_hash = hash_token(body.code.trim());
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT user_id, app_challenge FROM oauth_flows \
         WHERE code_hash = $1 AND code_used_at IS NULL AND code_expires_at > now() AND user_id IS NOT NULL \
         FOR UPDATE",
    )
    .bind(&code_hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::InvalidToken)?;
    let user_id: Uuid = row.try_get("user_id")?;
    let challenge: String = row.try_get("app_challenge")?;
    // Single use, whether or not the verifier matches.
    sqlx::query("UPDATE oauth_flows SET code_used_at = now() WHERE code_hash = $1")
        .bind(&code_hash)
        .execute(&mut *tx)
        .await?;
    if pkce_challenge(&body.code_verifier) != challenge {
        tx.commit().await?;
        return Err(ApiError::InvalidToken);
    }
    let user = fetch_user(&mut *tx, user_id)
        .await?
        .ok_or(ApiError::InvalidToken)?;
    let session_id = create_session(&mut tx, user.id, &device_id, &device_name).await?;
    let refresh_token = insert_refresh_token(&mut tx, session_id).await?;
    tx.commit().await?;
    tracing::info!(user_id = %user.id, session_id = %session_id, "signed in with google");
    tokens_json(&state, &user, session_id, refresh_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(claims: Value) -> String {
        format!(
            "{}.{}.sig",
            URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256"}"#),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        )
    }

    fn claims() -> Value {
        serde_json::json!({
            "iss": "https://accounts.google.com", "aud": "client-1", "exp": 2_000, "sub": "1234567890",
            "email": "Ada@Gmail.com", "email_verified": true, "name": " Ada Lovelace ", "nonce": "n-1"
        })
    }

    fn google() -> GoogleConfig {
        GoogleConfig::new("client-1", "secret")
    }

    fn check(patch: Value, now: i64) -> Result<GoogleIdentity, IdTokenError> {
        let mut c = claims();
        for (k, v) in patch.as_object().unwrap() {
            if v.is_null() {
                c.as_object_mut().unwrap().remove(k);
            } else {
                c[k] = v.clone();
            }
        }
        parse_id_token(&token(c), &google(), "n-1", now)
    }

    #[test]
    fn id_token_claims() {
        assert_eq!(
            check(serde_json::json!({}), 1_000).unwrap(),
            GoogleIdentity {
                subject: "1234567890".into(),
                email: "ada@gmail.com".into(),
                email_verified: true,
                name: "Ada Lovelace".into(),
                picture: None,
            }
        );
        use serde_json::json;
        // The picture claim is optional; an empty or absurdly long one counts as none.
        let picture = "https://lh3.googleusercontent.com/a/ACg8ocK=s96-c";
        assert_eq!(
            check(json!({"picture": format!(" {picture} ")}), 1_000)
                .unwrap()
                .picture
                .as_deref(),
            Some(picture)
        );
        for none in [json!(""), json!(5), json!("x".repeat(2049))] {
            assert_eq!(
                check(json!({"picture": none}), 1_000).unwrap().picture,
                None
            );
        }
        assert_eq!(
            check(json!({"aud": "other"}), 1_000),
            Err(IdTokenError::Claim("aud"))
        );
        assert!(check(json!({"aud": ["x", "client-1"]}), 1_000).is_ok());
        assert_eq!(
            check(json!({"iss": "https://evil.example"}), 1_000),
            Err(IdTokenError::Claim("iss"))
        );
        assert!(check(json!({"iss": "accounts.google.com"}), 1_000).is_ok());
        assert_eq!(check(json!({}), 2_000), Err(IdTokenError::Claim("exp")));
        assert_eq!(
            check(json!({"nonce": "other"}), 1_000),
            Err(IdTokenError::Claim("nonce"))
        );
        assert_eq!(
            check(json!({"nonce": null}), 1_000),
            Err(IdTokenError::Claim("nonce"))
        );
        assert_eq!(
            check(json!({"sub": ""}), 1_000),
            Err(IdTokenError::Claim("sub"))
        );
        assert_eq!(
            check(json!({"email": "nope"}), 1_000),
            Err(IdTokenError::Claim("email"))
        );
        assert!(
            !check(json!({"email_verified": false}), 1_000)
                .unwrap()
                .email_verified
        );
        assert!(
            !check(json!({"email_verified": null}), 1_000)
                .unwrap()
                .email_verified
        );
        assert!(
            check(json!({"email_verified": "true"}), 1_000)
                .unwrap()
                .email_verified
        );
        assert_eq!(
            parse_id_token("garbage", &google(), "n-1", 0),
            Err(IdTokenError::Malformed)
        );
    }

    #[test]
    fn app_redirect_must_be_loopback() {
        for ok in [
            "http://127.0.0.1:53682/callback",
            "http://localhost:9000/",
            "http://[::1]:1234/cb",
        ] {
            assert!(valid_app_redirect(ok).is_some(), "{ok}");
        }
        for bad in [
            "https://127.0.0.1:53682/callback",
            "http://127.0.0.1/callback",
            "http://127.0.0.1:0/callback",
            "http://evil.example:8080/callback",
            "http://127.0.0.1.evil.example:8080/",
            "http://user@127.0.0.1:8080/",
            "http://127.0.0.1:8080/?x=1",
            "http://127.0.0.1:8080/#f",
            "workdesk://callback",
            "",
        ] {
            assert!(valid_app_redirect(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn state_challenge_and_verifier_shapes() {
        assert!(valid_app_state("abcdefgh-_.~123"));
        assert!(!valid_app_state("short") && !valid_app_state("has space here"));
        assert!(!valid_app_state(&"a".repeat(129)));
        assert!(valid_challenge(&pkce_challenge(&"v".repeat(43))));
        assert!(!valid_challenge("abc") && !valid_challenge(&"=".repeat(43)));
        assert!(valid_verifier(&"v".repeat(43)) && valid_verifier(&"v~._-".repeat(25)));
        assert!(!valid_verifier(&"v".repeat(42)) && !valid_verifier(&"v".repeat(129)));
        assert!(!valid_verifier(&format!("{} ", "v".repeat(43))));
    }

    #[test]
    fn emails() {
        assert_eq!(normalize_email("  Ada@Example.COM "), "ada@example.com");
        assert!(is_valid_email("a@b.co"));
        for bad in ["", "a", "a@b", "a@.b.co", "a@b.co.", "a b@c.co", "a@@b.co"] {
            assert!(!is_valid_email(bad), "{bad}");
        }
    }
}
