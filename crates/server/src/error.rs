//! The contract's error type and body: `{"error": {"code", "message", "fields"?}}` (docs/sync-protocol.md → Errors).

use std::collections::BTreeMap;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// Errors returned by handlers. Each variant is one contract error code.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// 400 `validation` — `fields` maps a field name (e.g. `records[3].hlc`) to a sentence about it.
    #[error("validation failed")]
    Validation(BTreeMap<String, String>),
    /// 401 `unauthorized` — missing / malformed / expired access token, or its session was revoked.
    #[error("unauthorized")]
    Unauthorized,
    /// 401 `invalid_token` — unknown / expired / revoked refresh token; unknown / used / expired Google exchange
    /// code; PKCE verifier mismatch.
    #[error("invalid token")]
    InvalidToken,
    /// 401 `token_reused` — an already-rotated refresh token was presented; the session is now revoked.
    #[error("refresh token reused")]
    TokenReused,
    /// 401 `invalid_credentials` — the admin page's sign-in: wrong username or password ([`crate::admin`]).
    #[error("invalid credentials")]
    InvalidCredentials,
    /// 403 `forbidden` — a project action only the project's owner may take.
    #[error("forbidden")]
    Forbidden,
    /// 404 `not_found` — unknown route; Google endpoints when Google is not configured.
    #[error("not found")]
    NotFound,
    /// 404 `not_found` with a sentence saying what is missing (a project the caller cannot see, an invitation).
    #[error("not found: {0}")]
    Missing(&'static str),
    /// 405 `method_not_allowed` — a known route with the wrong HTTP method (not in the contract's table).
    #[error("method not allowed")]
    MethodNotAllowed,
    /// 409 `conflict` — the sentence says what is already there (a project id in use, a member already in).
    #[error("conflict: {0}")]
    Conflict(&'static str),
    /// 413 `payload_too_large` — request body over [`crate::MAX_BODY_BYTES`].
    #[error("payload too large")]
    PayloadTooLarge,
    /// 426 `unsupported_protocol` — `Workdesk-Protocol` outside the supported range.
    #[error("unsupported protocol")]
    UnsupportedProtocol,
    /// 429 `rate_limited`, with `Retry-After` (seconds).
    #[error("rate limited")]
    RateLimited { retry_after_secs: u64 },
    /// 500 `internal` — the detail is logged, never returned.
    #[error("internal error: {0}")]
    Internal(String),
}

impl ApiError {
    /// A `validation` error for one field; `message` is a sentence that names the field.
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        let mut fields = BTreeMap::new();
        fields.insert(field.into(), message.into());
        ApiError::Validation(fields)
    }

    pub fn internal(err: impl std::fmt::Display) -> Self {
        ApiError::Internal(err.to_string())
    }

    pub fn status(&self) -> StatusCode {
        match self {
            ApiError::Validation(_) => StatusCode::BAD_REQUEST,
            ApiError::Unauthorized
            | ApiError::InvalidToken
            | ApiError::TokenReused
            | ApiError::InvalidCredentials => StatusCode::UNAUTHORIZED,
            ApiError::Forbidden => StatusCode::FORBIDDEN,
            ApiError::NotFound | ApiError::Missing(_) => StatusCode::NOT_FOUND,
            ApiError::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ApiError::UnsupportedProtocol => StatusCode::UPGRADE_REQUIRED,
            ApiError::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            ApiError::Validation(_) => "validation",
            ApiError::Unauthorized => "unauthorized",
            ApiError::InvalidToken => "invalid_token",
            ApiError::TokenReused => "token_reused",
            ApiError::InvalidCredentials => "invalid_credentials",
            ApiError::Forbidden => "forbidden",
            ApiError::NotFound | ApiError::Missing(_) => "not_found",
            ApiError::MethodNotAllowed => "method_not_allowed",
            ApiError::Conflict(_) => "conflict",
            ApiError::PayloadTooLarge => "payload_too_large",
            ApiError::UnsupportedProtocol => "unsupported_protocol",
            ApiError::RateLimited { .. } => "rate_limited",
            ApiError::Internal(_) => "internal",
        }
    }

    /// A sentence a user can read. Never contains a token, an internal error or SQL.
    pub fn message(&self) -> String {
        match self {
            ApiError::Validation(fields) => match fields.values().next() {
                Some(first) if fields.len() == 1 => first.clone(),
                _ => "Some fields are invalid.".to_string(),
            },
            ApiError::Unauthorized => "You are signed out. Sign in again to keep syncing.".into(),
            ApiError::InvalidToken => {
                "This sign-in has expired or is no longer valid. Sign in again.".into()
            }
            ApiError::TokenReused => {
                "This session was signed out because its refresh token was used twice. Sign in again."
                    .into()
            }
            ApiError::InvalidCredentials => "Wrong username or password.".into(),
            ApiError::Forbidden => "Only the project's owner can do this.".into(),
            ApiError::NotFound => "Not found.".into(),
            ApiError::Missing(sentence) | ApiError::Conflict(sentence) => (*sentence).into(),
            ApiError::MethodNotAllowed => "This method is not allowed here.".into(),
            ApiError::PayloadTooLarge => "The request is too large (maximum 5 MiB).".into(),
            ApiError::UnsupportedProtocol => "Update Workdesk to keep syncing.".into(),
            ApiError::RateLimited { .. } => {
                "Too many requests. Wait a moment and try again.".into()
            }
            ApiError::Internal(_) => "Something went wrong on the server. Try again later.".into(),
        }
    }

    /// The JSON body of this error.
    pub fn body(&self) -> serde_json::Value {
        match self {
            ApiError::Validation(fields) => json!({
                "error": { "code": self.code(), "message": self.message(), "fields": fields }
            }),
            _ => json!({ "error": { "code": self.code(), "message": self.message() } }),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if let ApiError::Internal(detail) = &self {
            // Details come from sqlx / IO errors; they never contain request secrets.
            tracing::error!(error = %detail, "internal error");
        }
        let mut response = (self.status(), Json(self.body())).into_response();
        let headers = response.headers_mut();
        match &self {
            ApiError::RateLimited { retry_after_secs } => {
                if let Ok(v) = HeaderValue::from_str(&retry_after_secs.to_string()) {
                    headers.insert(header::RETRY_AFTER, v);
                }
            }
            ApiError::Unauthorized => {
                headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            }
            _ => {}
        }
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        ApiError::Internal(format!("database: {err}"))
    }
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            return ApiError::PayloadTooLarge;
        }
        match &rejection {
            JsonRejection::MissingJsonContentType(_) => ApiError::field(
                "body",
                "The request body must be JSON (Content-Type: application/json).",
            ),
            JsonRejection::JsonSyntaxError(_) => {
                ApiError::field("body", "The request body is not valid JSON.")
            }
            JsonRejection::JsonDataError(_) => data_error(&rejection.body_text()),
            _ => ApiError::field("body", "The request body could not be read."),
        }
    }
}

impl From<QueryRejection> for ApiError {
    fn from(_: QueryRejection) -> Self {
        ApiError::field("query", "The query parameters are invalid.")
    }
}

/// Turns serde's data error ("…: records[0]: missing field `hlc` at line 1 column 9" / "…: since: invalid type…")
/// into a field error naming the path, without echoing any value from the request.
fn data_error(text: &str) -> ApiError {
    const MISSING: &str = "missing field `";
    // axum: "Failed to deserialize the JSON body into the target type: <path>: <serde message>".
    let detail = text
        .split_once("target type: ")
        .map_or(text, |(_, rest)| rest);
    if let Some(start) = detail.find(MISSING) {
        let rest = &detail[start + MISSING.len()..];
        if let Some(end) = rest.find('`') {
            let name = &rest[..end];
            let prefix = detail[..start].trim_end_matches([' ', ':']);
            let field = if is_path(prefix) {
                format!("{prefix}.{name}")
            } else {
                name.to_string()
            };
            return ApiError::field(field.clone(), format!("{field} is required."));
        }
    }
    match detail.split_once(": ") {
        Some((path, _)) if is_path(path) => ApiError::field(
            path.to_string(),
            format!("{path} has the wrong type or value."),
        ),
        _ => ApiError::field("body", "The request body does not have the expected shape."),
    }
}

/// `records[0].hlc`-like paths from `serde_path_to_error` (no spaces, not the root `.`).
fn is_path(s: &str) -> bool {
    !s.is_empty() && s != "." && !s.contains(' ')
}

/// The contract body for a non-2xx response produced outside the handlers (405, the body-limit layer's 413, …).
pub fn error_for_status(status: StatusCode) -> Response {
    let err = match status.as_u16() {
        401 => ApiError::Unauthorized,
        403 => ApiError::Forbidden,
        404 => ApiError::NotFound,
        405 => ApiError::MethodNotAllowed,
        413 => ApiError::PayloadTooLarge,
        426 => ApiError::UnsupportedProtocol,
        429 => ApiError::RateLimited {
            retry_after_secs: 60,
        },
        _ if status.is_client_error() => ApiError::field("request", "The request is invalid."),
        _ => ApiError::Internal(format!("HTTP {status} from a middleware")),
    };
    let mut response = err.into_response();
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_body_shape() {
        let body = ApiError::TokenReused.body();
        assert_eq!(body["error"]["code"], "token_reused");
        assert!(body["error"].get("fields").is_none());

        let body = ApiError::field("records[3].hlc", "records[3].hlc is not a valid HLC.").body();
        assert_eq!(
            body,
            json!({ "error": { "code": "validation", "message": "records[3].hlc is not a valid HLC.",
                "fields": { "records[3].hlc": "records[3].hlc is not a valid HLC." } } })
        );
    }

    #[test]
    fn project_errors() {
        for (err, status, code) in [
            (ApiError::Forbidden, 403, "forbidden"),
            (ApiError::Missing("No such thing."), 404, "not_found"),
            (ApiError::Conflict("Already there."), 409, "conflict"),
        ] {
            assert_eq!(err.status().as_u16(), status);
            let body = err.body();
            assert_eq!(body["error"]["code"], code);
            assert!(body["error"].get("fields").is_none());
        }
        assert_eq!(
            ApiError::Conflict("Already there.").message(),
            "Already there."
        );
        assert_eq!(
            ApiError::Forbidden.message(),
            "Only the project's owner can do this."
        );
    }

    #[test]
    fn rate_limited_has_retry_after() {
        let response = ApiError::RateLimited {
            retry_after_secs: 42,
        }
        .into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "42");
    }

    fn field_of(err: ApiError) -> String {
        match err {
            ApiError::Validation(fields) => fields.keys().next().cloned().unwrap_or_default(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn serde_paths_become_fields() {
        let p = "Failed to deserialize the JSON body into the target type: ";
        assert_eq!(
            field_of(data_error(&format!(
                "{p}missing field `code` at line 1 column 2"
            ))),
            "code"
        );
        assert_eq!(
            field_of(data_error(&format!(
                "{p}records: invalid type: integer `5`, expected a sequence at line 1 column 13"
            ))),
            "records"
        );
        assert_eq!(
            field_of(data_error(&format!(
                "{p}refresh_token: invalid type: integer `5`, expected a string at line 1 column 19"
            ))),
            "refresh_token"
        );
        // Never echoes request values.
        let err = data_error(&format!(
            "{p}code: invalid type: integer `12345`, expected a string at line 1 column 9"
        ));
        assert!(!err.body().to_string().contains("12345"));
        assert_eq!(field_of(data_error("garbage")), "body");
    }
}
