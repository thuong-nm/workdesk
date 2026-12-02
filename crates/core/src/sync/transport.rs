//! What the sync engine needs from the server: push and pull. `crate::account::ApiClient` implements it over HTTP
//! (`docs/sync-protocol.md`); tests implement it in memory.

use std::future::Future;
use std::pin::Pin;

use super::wire::{PullResponse, PushResponse, SyncRecord};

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

/// The two sync calls of the protocol, for one signed-in account.
pub trait SyncTransport: Send + Sync {
    /// `POST /v1/sync/push` with at most 500 records.
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>>;

    /// `GET /v1/sync/pull?since=&limit=` (`limit` ≤ 500).
    fn pull(&self, since: i64, limit: usize)
        -> BoxFuture<'_, Result<PullResponse, TransportError>>;
}
