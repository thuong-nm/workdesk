//! Typed errors of the account client (`docs/sync-protocol.md` → Errors).

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::sync::TransportError;

/// An error of [`super::ApiClient`]. Messages are sentences a user can read; they never contain a token, a
/// sign-in code or a PKCE verifier.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApiError {
    /// The server could not be reached (DNS, connection, TLS, timeout).
    #[error("Can't reach the sync server: {0}")]
    Offline(String),
    /// `400 validation`; `fields` maps a field to its problem.
    #[error("{message}")]
    Validation {
        message: String,
        fields: BTreeMap<String, String>,
    },
    /// `401 unauthorized`: missing, expired or revoked access token.
    #[error("The sync server didn't accept this sign-in. Sign in again.")]
    Unauthorized,
    /// `401 invalid_token`: unknown / expired / revoked refresh token, or an unknown / used / expired Google
    /// exchange code or a PKCE mismatch.
    #[error("The sign-in has expired or was already used. Sign in again.")]
    InvalidToken,
    /// `401 token_reused`: an already-rotated refresh token was presented; the server ended the session.
    #[error("This sign-in was ended by the server. Sign in again.")]
    TokenReused,
    /// The refresh token was rejected; the credentials were deleted. `reason` is the server's code.
    #[error("You were signed out. Sign in again to keep syncing.")]
    SignedOut { reason: String },
    /// No refresh token is stored.
    #[error("You are not signed in.")]
    NotSignedIn,
    /// `404 not_found` (unknown route; Google endpoints when the server has no Google sign-in).
    #[error("The sync server doesn't offer this.")]
    NotFound,
    /// `404 not_found` on a project route: no such project, this account is not a member of it (any more), or (join)
    /// no invitation is pending for its email address. The text says which.
    #[error("{0}")]
    NoSuchProject(String),
    /// `403 forbidden`: an owner's action asked by an editor.
    #[error("{0}")]
    Forbidden(String),
    /// `409 conflict` (a project id taken by another account, an invited address that is already a member's).
    #[error("{0}")]
    Conflict(String),
    /// `413 payload_too_large`.
    #[error("Too much data for one request to the sync server.")]
    PayloadTooLarge,
    /// `429 rate_limited`; `retry_after` in seconds (`Retry-After`).
    #[error("Too many attempts. Wait a moment and try again.")]
    RateLimited { retry_after: Option<u64> },
    /// `426 unsupported_protocol`: this app is too old for the server.
    #[error("Update Workdesk to keep syncing.")]
    UnsupportedProtocol,
    /// Any other error answer (`500 internal`, unknown codes, a non-JSON body…).
    #[error("The sync server answered {status} {code}: {message}")]
    Server {
        status: u16,
        code: String,
        message: String,
    },
    /// A success answer that could not be read.
    #[error("The sync server sent an answer Workdesk can't read: {0}")]
    Decode(String),
    /// The Google sign-in was cancelled (in the app, or "Cancel" on Google's page).
    #[error("Sign-in was cancelled.")]
    Cancelled,
    /// Nobody came back from the browser in time.
    #[error("Timed out waiting for the browser. Try signing in again.")]
    TimedOut,
    /// Google says the account's email address is not verified (`?error=email_not_verified`).
    #[error("Your Google account's email address isn't verified. Verify it with Google, then sign in again.")]
    EmailNotVerified,
    /// The Google sign-in did not complete (`?error=provider_error`, the browser couldn't be opened, …).
    #[error("{0}")]
    SignInFailed(String),
    /// The credential store (OS keychain) failed.
    #[error("Can't use the system keychain: {0}")]
    Credentials(String),
    /// The server URL is not usable; the text says why (it never repeats the URL, which could hold a password).
    #[error("That is not a valid server address: {0}")]
    InvalidUrl(String),
}

impl ApiError {
    /// A stable machine-readable code (the protocol's code where one exists).
    pub fn code(&self) -> &'static str {
        match self {
            ApiError::Offline(_) => "offline",
            ApiError::Validation { .. } => "validation",
            ApiError::Unauthorized => "unauthorized",
            ApiError::InvalidToken => "invalid_token",
            ApiError::TokenReused => "token_reused",
            ApiError::SignedOut { .. } => "signed_out",
            ApiError::NotSignedIn => "not_signed_in",
            ApiError::NotFound | ApiError::NoSuchProject(_) => "not_found",
            ApiError::Forbidden(_) => "forbidden",
            ApiError::Conflict(_) => "conflict",
            ApiError::PayloadTooLarge => "payload_too_large",
            ApiError::RateLimited { .. } => "rate_limited",
            ApiError::UnsupportedProtocol => "unsupported_protocol",
            ApiError::Server { .. } => "server",
            ApiError::Decode(_) => "decode",
            ApiError::Cancelled => "cancelled",
            ApiError::TimedOut => "timed_out",
            ApiError::EmailNotVerified => "email_not_verified",
            ApiError::SignInFailed(_) => "sign_in_failed",
            ApiError::Credentials(_) => "credentials",
            ApiError::InvalidUrl(_) => "invalid_url",
        }
    }

    /// The error code of the app's commands (`docs/ipc.md` → Account & sync): `offline`, `server`, `auth`,
    /// `cancelled`, `keychain` or `invalid`.
    pub fn category(&self) -> &'static str {
        match self {
            ApiError::Offline(_) => "offline",
            ApiError::Cancelled => "cancelled",
            ApiError::Credentials(_) => "keychain",
            ApiError::InvalidUrl(_) => "invalid",
            ApiError::Unauthorized
            | ApiError::InvalidToken
            | ApiError::TokenReused
            | ApiError::SignedOut { .. }
            | ApiError::NotSignedIn
            | ApiError::TimedOut
            | ApiError::EmailNotVerified
            | ApiError::SignInFailed(_) => "auth",
            ApiError::Validation { .. }
            | ApiError::NotFound
            | ApiError::NoSuchProject(_)
            | ApiError::Forbidden(_)
            | ApiError::Conflict(_)
            | ApiError::PayloadTooLarge
            | ApiError::RateLimited { .. }
            | ApiError::UnsupportedProtocol
            | ApiError::Server { .. }
            | ApiError::Decode(_) => "server",
        }
    }

    /// `true` for network failures (retry later).
    pub fn is_offline(&self) -> bool {
        matches!(self, ApiError::Offline(_))
    }

    /// `true` when the user has to sign in (again).
    pub fn is_signed_out(&self) -> bool {
        matches!(self, ApiError::SignedOut { .. } | ApiError::NotSignedIn)
    }

    /// The field problems of a `validation` error.
    pub fn fields(&self) -> Option<&BTreeMap<String, String>> {
        match self {
            ApiError::Validation { fields, .. } => Some(fields),
            _ => None,
        }
    }

    /// Seconds to wait before retrying a rate-limited request.
    pub fn retry_after(&self) -> Option<u64> {
        match self {
            ApiError::RateLimited { retry_after } => *retry_after,
            _ => None,
        }
    }

    /// The HTTP status behind this error, when it came from an error answer.
    pub fn status(&self) -> Option<u16> {
        Some(match self {
            ApiError::Validation { .. } => 400,
            ApiError::Unauthorized | ApiError::InvalidToken | ApiError::TokenReused => 401,
            ApiError::NotFound | ApiError::NoSuchProject(_) => 404,
            ApiError::Forbidden(_) => 403,
            ApiError::Conflict(_) => 409,
            ApiError::PayloadTooLarge => 413,
            ApiError::UnsupportedProtocol => 426,
            ApiError::RateLimited { .. } => 429,
            ApiError::Server { status, .. } => *status,
            _ => return None,
        })
    }
}

/// How the sync engine sees an account error: connection problems are `Offline`, a lost session is `SignedOut`,
/// `426` is `UnsupportedProtocol` and everything else is `Server` (status `0` when there was no error answer, e.g.
/// an unreadable success body or a keychain failure).
impl From<ApiError> for TransportError {
    fn from(e: ApiError) -> Self {
        match e {
            ApiError::Offline(m) => TransportError::Offline(m),
            ApiError::SignedOut { .. } | ApiError::NotSignedIn => TransportError::SignedOut,
            ApiError::UnsupportedProtocol => TransportError::UnsupportedProtocol,
            ApiError::Server {
                status,
                code,
                message,
            } => TransportError::Server {
                status,
                code,
                message,
            },
            other => TransportError::Server {
                status: other.status().unwrap_or(0),
                code: other.code().to_string(),
                message: other.to_string(),
            },
        }
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    fields: Option<BTreeMap<String, serde_json::Value>>,
}

/// Maps an error answer (status, `Retry-After` seconds, body) to an [`ApiError`]: by the protocol's `code`, else by
/// the status.
pub(crate) fn from_response(status: u16, retry_after: Option<u64>, body: &[u8]) -> ApiError {
    if status == 426 {
        return ApiError::UnsupportedProtocol;
    }
    let detail = serde_json::from_slice::<ErrorBody>(body)
        .ok()
        .map(|b| b.error);
    let code = detail.as_ref().map(|d| d.code.as_str()).unwrap_or("");
    let message = detail
        .as_ref()
        .map(|d| d.message.trim().to_string())
        .filter(|m| !m.is_empty());
    match code {
        "validation" => ApiError::Validation {
            message: message.unwrap_or_else(|| "The sync server refused the request.".into()),
            fields: detail
                .and_then(|d| d.fields)
                .unwrap_or_default()
                .into_iter()
                .map(|(k, v)| {
                    let v = match v {
                        serde_json::Value::String(s) => s,
                        other => other.to_string(),
                    };
                    (k, v)
                })
                .collect(),
        },
        "unauthorized" => ApiError::Unauthorized,
        "invalid_token" => ApiError::InvalidToken,
        "token_reused" => ApiError::TokenReused,
        "not_found" => ApiError::NotFound,
        "forbidden" => ApiError::Forbidden(
            message.unwrap_or_else(|| "Only the project's owner can do that.".into()),
        ),
        "conflict" => ApiError::Conflict(
            message.unwrap_or_else(|| "That conflicts with what the sync server holds.".into()),
        ),
        "payload_too_large" => ApiError::PayloadTooLarge,
        "rate_limited" => ApiError::RateLimited { retry_after },
        "unsupported_protocol" => ApiError::UnsupportedProtocol,
        _ => match status {
            401 if code.is_empty() => ApiError::Unauthorized,
            404 if code.is_empty() => ApiError::NotFound,
            413 if code.is_empty() => ApiError::PayloadTooLarge,
            429 if code.is_empty() => ApiError::RateLimited { retry_after },
            _ => ApiError::Server {
                status,
                code: if code.is_empty() {
                    if status >= 500 {
                        "internal".into()
                    } else {
                        "http".into()
                    }
                } else {
                    code.to_string()
                },
                message: message.unwrap_or_else(|| format!("HTTP {status}")),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(code: &str) -> Vec<u8> {
        format!(r#"{{"error":{{"code":"{code}","message":"Readable."}}}}"#).into_bytes()
    }

    #[test]
    fn maps_every_protocol_code() {
        let e = from_response(
            400,
            None,
            br#"{"error":{"code":"validation","message":"records[3].hlc is not a valid HLC.","fields":{"records[3].hlc":"bad","n":3}}}"#,
        );
        assert_eq!(e.to_string(), "records[3].hlc is not a valid HLC.");
        assert_eq!(e.fields().unwrap()["records[3].hlc"], "bad");
        assert_eq!(e.fields().unwrap()["n"], "3");
        assert_eq!(
            from_response(401, None, &body("unauthorized")),
            ApiError::Unauthorized
        );
        assert_eq!(
            from_response(401, None, &body("invalid_token")),
            ApiError::InvalidToken
        );
        assert_eq!(
            from_response(401, None, &body("token_reused")),
            ApiError::TokenReused
        );
        assert_eq!(
            from_response(404, None, &body("not_found")),
            ApiError::NotFound
        );
        assert_eq!(
            from_response(413, None, &body("payload_too_large")),
            ApiError::PayloadTooLarge
        );
        assert_eq!(
            from_response(403, None, &body("forbidden")),
            ApiError::Forbidden("Readable.".into())
        );
        assert_eq!(
            from_response(409, None, &body("conflict")),
            ApiError::Conflict("Readable.".into())
        );
        let limited = from_response(429, Some(30), &body("rate_limited"));
        assert_eq!(limited.retry_after(), Some(30));
        assert_eq!(
            from_response(426, None, &body("unsupported_protocol")),
            ApiError::UnsupportedProtocol
        );
        assert_eq!(
            from_response(500, None, &body("internal")),
            ApiError::Server {
                status: 500,
                code: "internal".into(),
                message: "Readable.".into()
            }
        );
    }

    #[test]
    fn falls_back_to_the_status() {
        assert_eq!(from_response(426, None, b""), ApiError::UnsupportedProtocol);
        assert_eq!(from_response(401, None, b"nope"), ApiError::Unauthorized);
        assert_eq!(from_response(404, None, b"<html>"), ApiError::NotFound);
        assert_eq!(from_response(413, None, b""), ApiError::PayloadTooLarge);
        assert_eq!(
            from_response(429, Some(5), b""),
            ApiError::RateLimited {
                retry_after: Some(5)
            }
        );
        assert!(matches!(
            from_response(503, None, b"<html>"),
            ApiError::Server { status: 503, ref code, .. } if code == "internal"
        ));
    }

    #[test]
    fn maps_to_transport_errors() {
        assert_eq!(
            TransportError::from(ApiError::Offline("refused".into())),
            TransportError::Offline("refused".into())
        );
        assert_eq!(
            TransportError::from(ApiError::SignedOut {
                reason: "token_reused".into()
            }),
            TransportError::SignedOut
        );
        assert_eq!(
            TransportError::from(ApiError::NotSignedIn),
            TransportError::SignedOut
        );
        assert_eq!(
            TransportError::from(ApiError::UnsupportedProtocol),
            TransportError::UnsupportedProtocol
        );
        assert!(matches!(
            TransportError::from(from_response(400, None, &body("validation"))),
            TransportError::Server { status: 400, ref code, .. } if code == "validation"
        ));
        assert!(matches!(
            TransportError::from(ApiError::RateLimited { retry_after: None }),
            TransportError::Server { status: 429, ref code, .. } if code == "rate_limited"
        ));
        assert!(matches!(
            TransportError::from(ApiError::Decode("x".into())),
            TransportError::Server { status: 0, ref code, .. } if code == "decode"
        ));
    }

    #[test]
    fn categories_match_the_app_codes() {
        assert_eq!(ApiError::Offline(String::new()).category(), "offline");
        assert_eq!(ApiError::Cancelled.category(), "cancelled");
        assert_eq!(ApiError::EmailNotVerified.category(), "auth");
        assert_eq!(ApiError::Credentials(String::new()).category(), "keychain");
        assert_eq!(ApiError::InvalidUrl(String::new()).category(), "invalid");
        assert_eq!(ApiError::UnsupportedProtocol.category(), "server");
    }
}
