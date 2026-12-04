//! What the sync engine needs from the server: push, pull (per workspace) and the account's projects.
//! `crate::account::ApiClient` implements it over HTTP (`docs/sync-protocol.md`); tests implement it in memory.

use std::future::Future;
use std::pin::Pin;

use super::wire::{
    NotificationPage, ProjectList, PullResponse, PushResponse, ServerProject, SyncRecord,
};
use crate::account::User;

/// A boxed, `Send` future (keeps [`SyncTransport`] usable as a trait object without extra crates).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Why a push or pull failed. Messages are readable sentences and never contain a token.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// The server could not be reached (DNS, connection, timeout, TLS). Retry with backoff.
    #[error("Can't reach the sync server: {0}")]
    Offline(String),
    /// The session is gone (refresh token rejected): the user must sign in again. Stop syncing.
    #[error("You were signed out. Sign in again to keep syncing.")]
    SignedOut,
    /// `426 unsupported_protocol`: this app is too old for the server. Stop until the app is updated.
    #[error("Update Workdesk to keep syncing.")]
    UnsupportedProtocol,
    /// Any other error answer (`docs/sync-protocol.md` → Errors).
    #[error("The sync server answered {status} {code}: {message}")]
    Server {
        status: u16,
        code: String,
        message: String,
    },
}

impl TransportError {
    /// `true` for a `404 not_found` answer (e.g. the pull of a project the account is no longer a member of).
    pub fn is_not_found(&self) -> bool {
        matches!(self, TransportError::Server { status: 404, .. })
    }

    /// `true` when syncing must stop (session gone, app too old): every later call would fail the same way.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            TransportError::SignedOut | TransportError::UnsupportedProtocol
        )
    }

    /// The machine-readable code shown in the sync status (`last_error_code`).
    pub fn code(&self) -> &str {
        match self {
            TransportError::Offline(_) => "offline",
            TransportError::SignedOut => "signed_out",
            TransportError::UnsupportedProtocol => "unsupported_protocol",
            TransportError::Server { .. } => "server",
        }
    }
}

/// The calls of the protocol the sync engine makes, for one signed-in account.
pub trait SyncTransport: Send + Sync {
    /// `POST /v1/sync/push` with at most 500 records (of the personal workspace and of projects).
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>>;

    /// `GET /v1/sync/pull?since=&limit=&workspace=` (`limit` ≤ 500): `workspace` `None` = the personal workspace,
    /// else a project's id (`404 not_found` when the account is not a member of it).
    fn pull<'a>(
        &'a self,
        workspace: Option<&'a str>,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'a, Result<PullResponse, TransportError>>;

    /// `GET /v1/projects`: the account's projects and the invitations to it.
    fn projects(&self) -> BoxFuture<'_, Result<ProjectList, TransportError>>;

    /// `POST /v1/projects {id, name}`: registers a project created on this device (idempotent).
    fn register_project<'a>(
        &'a self,
        id: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<ServerProject, TransportError>>;

    /// `DELETE /v1/projects/{id}` (owner): deletes a project on the server, for every member. The engine sends it
    /// only for a project deleted here before its registration was confirmed (`404` = already gone). The default
    /// fails as unsupported: the deletion is then kept, and the project stays away from this database.
    fn delete_project<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), TransportError>> {
        let _ = id;
        Box::pin(async {
            Err(TransportError::Server {
                status: 501,
                code: "unsupported".into(),
                message: "This sync transport can't delete projects.".into(),
            })
        })
    }

    /// `GET /v1/notifications?after=`: this account's events after the `seq` `after`, oldest first. A server without
    /// the feed answers an empty page (its `404` is not an error). The default has none.
    fn notifications(&self, after: i64) -> BoxFuture<'_, Result<NotificationPage, TransportError>> {
        let _ = after;
        Box::pin(async { Ok(NotificationPage::default()) })
    }

    /// The signed-in account as the server last described it, when known (the owner of a project created offline).
    fn user(&self) -> Option<User> {
        None
    }
}
