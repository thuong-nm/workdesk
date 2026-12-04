//! The `Workdesk-Protocol` header (docs/sync-protocol.md → Versioning).
//!
//! The server speaks [`PROTOCOL_VERSION`] (`N`) and still serves every version down to [`MIN_PROTOCOL_VERSION`] (at
//! least `N − 1`; version 5 keeps serving 3 and 2, which costs nothing). A `/v1/*` request without the header is version 1;
//! any value outside `[MIN, N]` is answered with
//! `426 unsupported_protocol`. The accepted version is stored in the request extensions as [`ClientProtocol`], so the
//! handlers keep the `N − 1` behaviour for `N − 1` clients (see [`crate::sync`]: entities newer than the client's
//! version, field stamps, projects). Every response carries `Workdesk-Protocol: N`.
//!
//! The browser routes of the Google sign-in ([`UNVERSIONED_PATHS`]) are not versioned: a browser sends no header,
//! and they answer with HTML pages and redirects, not the protocol. Neither are the admin page's API and the
//! website's counts ([`UNVERSIONED_PREFIXES`]): the website calls them, not the app.
//!
//! | Version | Change |
//! |---|---|
//! | 1 | First version. No longer served. |
//! | 2 | Entity `notes`. |
//! | 3 | Projects (`/v1/projects`, `GET /v1/sync/pull?workspace=`) and per-field merge (record `fields`, push outcomes `merged` and `refused`). A version-2 client reaches its personal workspace only, without field stamps. |
//! | 4 | Project roles: managers and developers (who see only the tasks assigned to them: `hidden` pull records, push refusals `forbidden` and `not_visible`), member people, an invitation's role, its email and `PATCH /v1/projects/{id}/members/{user_id}`. A version-3 client sees `editor` for both roles; as a developer it gets `426` for that project. |
//! | 5 | Entities `drawings` and `drawing_elements` (personal workspace only); `GET /v1/notifications` ([`crate::notifications`]). A version-4 client is served without the entities. |

use axum::extract::{FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{HeaderName, HeaderValue};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;

/// The server's current protocol version `N`.
pub const PROTOCOL_VERSION: u32 = 5;
/// The oldest version still served: version 2 (Workdesk 0.1.1), at least `N − 1`.
pub const MIN_PROTOCOL_VERSION: u32 = 2;
/// The version assumed for a request without the header.
pub const VERSION_WITHOUT_HEADER: u32 = 1;
/// The first version with field stamps (record `fields`) and the push outcomes `merged` and `refused`.
pub const FIELDS_SINCE: u32 = 3;
/// The first version with projects: `/v1/projects`, records of other workspaces, `GET /pull?workspace=`.
pub const PROJECTS_SINCE: u32 = 3;
/// The first version with project roles (manager, developer), hidden pull records and member people.
pub const ROLES_SINCE: u32 = 4;
/// The first version with drawings (entities `drawings` and `drawing_elements`).
pub const DRAWINGS_SINCE: u32 = 5;
/// Paths under `/v1/` that a browser opens (the Google sign-in): never versioned.
pub const UNVERSIONED_PATHS: [&str; 2] = ["/v1/auth/google/start", "/v1/auth/google/callback"];
/// Prefixes under `/v1/` that the website calls (the admin page, [`crate::admin`]; its counts, [`crate::stats`]):
/// never versioned, and not part of the sync protocol.
pub const UNVERSIONED_PREFIXES: [&str; 2] = ["/v1/admin/", "/v1/stats/"];
/// `Workdesk-Protocol` (header names are case-insensitive; HTTP/1 sends it as written here).
pub const PROTOCOL_HEADER: HeaderName = HeaderName::from_static("workdesk-protocol");

/// The protocol version a client announced (and the server accepted) for this request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientProtocol(pub u32);

/// The version a request speaks, or `None` when the server does not support it.
pub fn negotiate(header: Option<&HeaderValue>) -> Option<u32> {
    let version = match header {
        None => VERSION_WITHOUT_HEADER,
        Some(value) => {
            // ASCII digits only (`u32::from_str` would also take a leading `+`).
            let digits = value.to_str().ok()?.trim();
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            digits.parse::<u32>().ok()?
        }
    };
    (MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION)
        .contains(&version)
        .then_some(version)
}

/// Middleware: `426 unsupported_protocol` for `/v1/*` requests in an unsupported version, else records the
/// [`ClientProtocol`] and continues. Other paths (`/healthz`), the browser routes ([`UNVERSIONED_PATHS`]) and the
/// website's routes ([`UNVERSIONED_PREFIXES`]) are not versioned.
pub async fn check_version(mut req: Request, next: Next) -> Response {
    let path = req.uri().path();
    if !path.starts_with("/v1/")
        || UNVERSIONED_PATHS.contains(&path)
        || UNVERSIONED_PREFIXES.iter().any(|p| path.starts_with(p))
    {
        return next.run(req).await;
    }
    match negotiate(req.headers().get(&PROTOCOL_HEADER)) {
        Some(version) => {
            req.extensions_mut().insert(ClientProtocol(version));
            next.run(req).await
        }
        None => ApiError::UnsupportedProtocol.into_response(),
    }
}

/// Middleware (outermost): every response carries `Workdesk-Protocol: N`.
pub async fn add_version_header(req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    response
        .headers_mut()
        .insert(PROTOCOL_HEADER, HeaderValue::from(PROTOCOL_VERSION));
    response
}

impl<S: Send + Sync> FromRequestParts<S> for ClientProtocol {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(parts
            .extensions
            .get::<ClientProtocol>()
            .copied()
            .unwrap_or(ClientProtocol(VERSION_WITHOUT_HEADER)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Option<u32> {
        negotiate(Some(&HeaderValue::from_str(s).unwrap()))
    }

    #[test]
    fn supported_range() {
        assert_eq!((MIN_PROTOCOL_VERSION, PROTOCOL_VERSION), (2, 5));
        const {
            assert!(
                MIN_PROTOCOL_VERSION < PROTOCOL_VERSION
                    && FIELDS_SINCE < PROTOCOL_VERSION
                    && PROJECTS_SINCE < PROTOCOL_VERSION
                    && ROLES_SINCE < PROTOCOL_VERSION
                    && DRAWINGS_SINCE == PROTOCOL_VERSION
            )
        };
        // No header is version 1, which is no longer served.
        assert_eq!(negotiate(None), None);
        assert_eq!(v("2"), Some(2));
        assert_eq!(v(" 2 "), Some(2));
        assert_eq!(v("3"), Some(3));
        assert_eq!(v(" 3"), Some(3));
        assert_eq!(v("4"), Some(4));
        assert_eq!(v(" 4 "), Some(4));
        assert_eq!(v("5"), Some(5));
        for bad in [
            "0",
            "1",
            " 1 ",
            "6",
            "-1",
            "abc",
            "",
            "1.0",
            "2.0",
            "3.0",
            "+4",
            "4.0",
            "5.0",
            "99999999999",
        ] {
            assert_eq!(v(bad), None, "{bad:?}");
        }
    }
}
