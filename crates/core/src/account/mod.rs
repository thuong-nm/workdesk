//! Account client: Sign in with Google, tokens and the sync calls (`docs/sync-protocol.md`).
//!
//! - Every request carries `Workdesk-Protocol: 1` ([`crate::sync::PROTOCOL_VERSION`]); error answers become typed
//!   [`ApiError`]s (`426` → [`ApiError::UnsupportedProtocol`]).
//! - The access token lives in memory only. The refresh token goes through a [`CredentialStore`] (the OS keychain in
//!   the app) under the normalized server URL ([`ApiClient::credential_key`]). A client created while the store
//!   holds a refresh token is signed in and gets an access token on first use.
//! - Authorized calls refresh **once** on `401 unauthorized` and retry. Refreshes are single-flight: concurrent
//!   callers wait for the one in progress and reuse its token. Every refresh rotates the refresh token and the new
//!   one is stored at once. When the server rejects the refresh token (`invalid_token` / `token_reused` /
//!   `unauthorized`) the credentials are deleted, the state becomes [`AuthState::Expired`] and the call fails with
//!   [`ApiError::SignedOut`].
//! - Tokens, sign-in codes and PKCE verifiers never reach logs, `Debug` output or error messages.
//!
//! Use one client per server URL; sign out ([`ApiClient::logout`]) before signing in with another account.

pub mod credentials;
pub mod error;
pub mod google;
pub mod types;

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE, RETRY_AFTER};
use reqwest::{Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::sync::watch;

pub use crate::profile::DEFAULT_SERVER_URL;
pub use credentials::{CredentialError, CredentialStore, MemoryCredentialStore};
pub use error::ApiError;
pub use google::GOOGLE_SIGN_IN_TIMEOUT;
/// Cancels a waiting [`ApiClient::sign_in_with_google`] (re-exported so the app needs no extra crate).
pub use tokio_util::sync::CancellationToken;
pub use types::{AuthSession, AuthState, Tokens, User};

use crate::sync::{
    BoxFuture, PullResponse, PushResponse, SyncRecord, SyncTransport, TransportError,
    PROTOCOL_VERSION,
};
use types::{ProvidersEnvelope, UserEnvelope};

/// The protocol version header (`docs/sync-protocol.md` → Versioning).
pub const PROTOCOL_HEADER: &str = "workdesk-protocol";

/// `Workdesk/<version>`.
pub const USER_AGENT: &str = concat!("Workdesk/", env!("CARGO_PKG_VERSION"));

/// Tunables of an [`ApiClient`].
#[derive(Debug, Clone)]
pub struct ClientOptions {
    /// Time to establish a connection.
    pub connect_timeout: Duration,
    /// Whole-request timeout.
    pub timeout: Duration,
    /// Timeout of [`ApiClient::probe`].
    pub probe_timeout: Duration,
    /// How long [`ApiClient::logout`] tries to reach the server before signing out locally anyway.
    pub logout_timeout: Duration,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(10),
            timeout: Duration::from_secs(30),
            probe_timeout: Duration::from_secs(5),
            logout_timeout: Duration::from_secs(10),
        }
    }
}

/// The in-memory half of the session. Guarded by one mutex together with every credential store write, so a
/// sign-out can never be undone by a refresh that finishes after it.
#[derive(Default)]
struct Session {
    access: Option<Access>,
    /// The latest refresh token (also in the credential store). `None` = read it from the store.
    refresh: Option<String>,
    /// Bumped by every sign-in and sign-out; a refresh started in an older epoch is discarded.
    epoch: u64,
}

struct Access {
    token: String,
    /// Refresh before this instant (a little before the real expiry).
    refresh_after: Instant,
}

/// HTTP client of a Workdesk sync server. Share it behind an `Arc`.
pub struct ApiClient {
    base: String,
    http: reqwest::Client,
    creds: Arc<dyn CredentialStore>,
    probe_timeout: Duration,
    logout_timeout: Duration,
    session: Mutex<Session>,
    refresh_lock: tokio::sync::Mutex<()>,
    auth: watch::Sender<AuthState>,
}

impl std::fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiClient")
            .field("server_url", &self.base)
            .field("auth", &*self.auth.borrow())
            .finish_non_exhaustive()
    }
}

/// Normalizes a server URL: trimmed, `http`/`https` with a host, no query, fragment or user info, no trailing `/`.
/// The result is also the [`CredentialStore`] key of that server's refresh token.
pub fn normalize_server_url(url: &str) -> Result<String, ApiError> {
    let parsed = url::Url::parse(url.trim()).map_err(|_| {
        ApiError::InvalidUrl("use an address like https://workdesk.example.com".into())
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(ApiError::InvalidUrl(
            "the address must start with https:// (or http://)".into(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ApiError::InvalidUrl(
            "the address must not contain a user name or password".into(),
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(ApiError::InvalidUrl(
            "the address must not contain ? or #".into(),
        ));
    }
    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

/// reqwest is built without a default crypto provider (one TLS stack with the app: rustls + ring).
fn install_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        // Fails only when another thread installed one first, which is just as good.
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

/// `e` and its sources, without the URL.
fn describe(e: &(dyn std::error::Error + 'static)) -> String {
    let mut msg = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        let s_msg = s.to_string();
        if !msg.contains(&s_msg) {
            msg.push_str(": ");
            msg.push_str(&s_msg);
        }
        source = s.source();
    }
    msg
}

fn network_error(e: reqwest::Error) -> ApiError {
    let e = e.without_url();
    if e.is_decode() {
        ApiError::Decode(describe(&e))
    } else {
        ApiError::Offline(describe(&e))
    }
}

/// Decodes a JSON answer. The error never quotes the body (it may hold tokens): only where reading stopped.
pub(crate) async fn decode<T: DeserializeOwned>(resp: Response) -> Result<T, ApiError> {
    let bytes = resp.bytes().await.map_err(network_error)?;
    serde_json::from_slice(&bytes).map_err(|e| {
        let what = match e.classify() {
            serde_json::error::Category::Io | serde_json::error::Category::Eof => "incomplete",
            serde_json::error::Category::Syntax => "not JSON",
            serde_json::error::Category::Data => "not in the expected shape",
        };
        ApiError::Decode(format!(
            "the answer is {what} (line {}, column {})",
            e.line(),
            e.column()
        ))
    })
}

#[derive(Serialize)]
struct RefreshBody<'a> {
    refresh_token: &'a str,
}

impl ApiClient {
    /// A client for `server_url` (e.g. [`DEFAULT_SERVER_URL`]; `/v1/…` is appended per endpoint) that keeps the
    /// refresh token in `creds`.
    pub fn new(server_url: &str, creds: Arc<dyn CredentialStore>) -> Result<Self, ApiError> {
        Self::with_options(server_url, creds, ClientOptions::default())
    }

    pub fn with_options(
        server_url: &str,
        creds: Arc<dyn CredentialStore>,
        options: ClientOptions,
    ) -> Result<Self, ApiError> {
        let base = normalize_server_url(server_url)?;
        install_crypto_provider();
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static(PROTOCOL_HEADER),
            HeaderValue::from(PROTOCOL_VERSION),
        );
        let http = reqwest::Client::builder()
            .connect_timeout(options.connect_timeout)
            .timeout(options.timeout)
            .user_agent(USER_AGENT)
            .default_headers(headers)
            // The API never redirects; never forward a bearer token anywhere else.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| {
                ApiError::Offline(format!("can't set up secure connections: {}", describe(&e)))
            })?;
        let state = match creds.get(&base) {
            Ok(Some(_)) => AuthState::SignedIn,
            Ok(None) => AuthState::SignedOut,
            Err(e) => {
                tracing::warn!("can't read the stored sign-in: {e}");
                AuthState::SignedOut
            }
        };
        Ok(Self {
            base,
            http,
            creds,
            probe_timeout: options.probe_timeout,
            logout_timeout: options.logout_timeout,
            session: Mutex::new(Session::default()),
            refresh_lock: tokio::sync::Mutex::new(()),
            auth: watch::channel(state).0,
        })
    }

    /// The normalized server URL (no trailing `/`).
    pub fn server_url(&self) -> &str {
        &self.base
    }

    /// The [`CredentialStore`] key of this server's refresh token: the normalized server URL.
    pub fn credential_key(&self) -> &str {
        &self.base
    }

    /// The current authentication state.
    pub fn auth_state(&self) -> AuthState {
        *self.auth.borrow()
    }

    /// Follows authentication changes: sign-in, sign-out, and [`AuthState::Expired`] when the server ends the
    /// session.
    pub fn subscribe_auth(&self) -> watch::Receiver<AuthState> {
        self.auth.subscribe()
    }

    /// `true` while a refresh token is stored.
    pub fn is_signed_in(&self) -> bool {
        self.auth_state() == AuthState::SignedIn
    }

    pub(crate) fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    fn lock_session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_auth(&self, state: AuthState) {
        self.auth.send_if_modified(|s| {
            if *s == state {
                false
            } else {
                *s = state;
                true
            }
        });
    }

    fn valid_access(&self) -> Option<String> {
        self.lock_session()
            .access
            .as_ref()
            .filter(|a| a.refresh_after > Instant::now())
            .map(|a| a.token.clone())
    }

    /// Keeps fresh tokens. `epoch`: the epoch a refresh started in (discarded when a sign-in or sign-out happened
    /// meanwhile); `None` for a new sign-in, which starts a new epoch.
    pub(crate) fn accept(&self, tokens: &Tokens, epoch: Option<u64>) -> Result<(), ApiError> {
        let mut s = self.lock_session();
        match epoch {
            Some(e) if e != s.epoch => return Err(ApiError::NotSignedIn),
            Some(_) => {}
            None => s.epoch += 1,
        }
        if let Err(e) = self.creds.set(&self.base, &tokens.refresh_token) {
            // Still signed in until the app quits (the token is kept in memory).
            tracing::warn!("can't store the sign-in in the keychain: {e}");
        }
        let lifetime = tokens.expires_in.max(0) as u64;
        let margin = (lifetime / 4).min(30);
        s.access = Some(Access {
            token: tokens.access_token.clone(),
            refresh_after: Instant::now() + Duration::from_secs(lifetime - margin),
        });
        s.refresh = Some(tokens.refresh_token.clone());
        // Published under the lock, so a concurrent sign-out can't be overtaken by this state.
        self.set_auth(AuthState::SignedIn);
        Ok(())
    }

    /// Drops every token (memory and credential store) and switches to `state`; only if the session is still in
    /// `epoch` when given. Returns whether it did.
    fn forget(&self, state: AuthState, epoch: Option<u64>) -> Result<bool, ApiError> {
        let mut s = self.lock_session();
        if epoch.is_some_and(|e| e != s.epoch) {
            return Ok(false);
        }
        s.epoch += 1;
        s.access = None;
        s.refresh = None;
        let deleted = self
            .creds
            .delete(&self.base)
            .map_err(|e| ApiError::Credentials(e.0));
        self.set_auth(state);
        drop(s);
        deleted.map(|()| true)
    }

    /// Sends a request; any non-2xx answer becomes an [`ApiError`].
    pub(crate) async fn send(&self, rb: RequestBuilder) -> Result<Response, ApiError> {
        let resp = rb.send().await.map_err(network_error)?;
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let retry_after = resp
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok());
        let body = resp.bytes().await.unwrap_or_default();
        Err(error::from_response(status.as_u16(), retry_after, &body))
    }

    /// `POST /v1/auth/refresh`. The caller holds `refresh_lock`.
    async fn do_refresh(&self) -> Result<String, ApiError> {
        let (epoch, remembered) = {
            let s = self.lock_session();
            (s.epoch, s.refresh.clone())
        };
        let refresh_token = match remembered {
            Some(t) => t,
            None => match self.creds.get(&self.base) {
                Ok(Some(t)) => t,
                Ok(None) => {
                    if self.auth_state() == AuthState::SignedIn {
                        self.set_auth(AuthState::SignedOut);
                    }
                    return Err(ApiError::NotSignedIn);
                }
                Err(e) => return Err(ApiError::Credentials(e.0)),
            },
        };
        let res = self
            .send(
                self.http
                    .post(self.endpoint("/v1/auth/refresh"))
                    .json(&RefreshBody {
                        refresh_token: &refresh_token,
                    }),
            )
            .await;
        // A sign-in or sign-out that happened meanwhile wins: its session (or none) is the answer.
        let current = || self.valid_access().ok_or(ApiError::NotSignedIn);
        match res {
            Ok(resp) => {
                let tokens: Tokens = decode(resp).await?;
                match self.accept(&tokens, Some(epoch)) {
                    Ok(()) => Ok(tokens.access_token),
                    Err(_) => current(),
                }
            }
            Err(e @ (ApiError::InvalidToken | ApiError::TokenReused | ApiError::Unauthorized)) => {
                let reason = e.code();
                match self.forget(AuthState::Expired, Some(epoch)) {
                    Ok(true) => tracing::warn!(reason, "the server ended the session; signed out"),
                    Ok(false) => return current(),
                    Err(e) => tracing::warn!(reason, "signed out, but {e}"),
                }
                Err(ApiError::SignedOut {
                    reason: reason.to_string(),
                })
            }
            Err(e) => Err(e),
        }
    }

    /// Single-flight refresh. `stale`: the access token the server just rejected; when another caller already
    /// replaced it, its token is reused without a second refresh.
    async fn fresh_access(&self, stale: Option<&str>) -> Result<String, ApiError> {
        let _guard = self.refresh_lock.lock().await;
        if let Some(t) = self.valid_access() {
            if stale != Some(t.as_str()) {
                return Ok(t);
            }
        }
        self.do_refresh().await
    }

    async fn access_token(&self) -> Result<String, ApiError> {
        match self.valid_access() {
            Some(t) => Ok(t),
            None => self.fresh_access(None).await,
        }
    }

    /// An authorized request, with one refresh and retry on `401 unauthorized`.
    async fn authed(
        &self,
        method: Method,
        path: &str,
        json: Option<Vec<u8>>,
    ) -> Result<Response, ApiError> {
        let mut request = self.http.request(method, self.endpoint(path));
        if let Some(body) = json {
            request = request.header(CONTENT_TYPE, "application/json").body(body);
        }
        let attempt = |token: &str| {
            request
                .try_clone()
                .map(|r| r.bearer_auth(token))
                .ok_or_else(|| ApiError::Decode("the request can't be sent twice".into()))
        };
        let token = self.access_token().await?;
        match self.send(attempt(&token)?).await {
            Err(ApiError::Unauthorized) => {
                let fresh = self.fresh_access(Some(&token)).await?;
                self.send(attempt(&fresh)?).await
            }
            other => other,
        }
    }

    // ------------------------------------------------------------------------------------------------- auth

    /// `GET /v1/auth/providers`: the sign-in providers the server offers (`["google"]`, or `[]`).
    pub async fn providers(&self) -> Result<Vec<String>, ApiError> {
        let resp = self
            .send(self.http.get(self.endpoint("/v1/auth/providers")))
            .await?;
        Ok(decode::<ProvidersEnvelope>(resp).await?.providers)
    }

    /// `GET /v1/auth/me`.
    pub async fn me(&self) -> Result<User, ApiError> {
        let resp = self.authed(Method::GET, "/v1/auth/me", None).await?;
        Ok(decode::<UserEnvelope>(resp).await?.user)
    }

    /// Signs out: `POST /v1/auth/logout` when signed in (best effort, at most `logout_timeout`: offline or a server
    /// error is logged and ignored), then always deletes the local credentials and switches to
    /// [`AuthState::SignedOut`]. Fails only when the credential store can't delete the token (the client is signed
    /// out anyway).
    pub async fn logout(&self) -> Result<(), ApiError> {
        if self.auth_state() == AuthState::SignedIn {
            let server = tokio::time::timeout(
                self.logout_timeout,
                self.authed(Method::POST, "/v1/auth/logout", None),
            )
            .await;
            match server {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => {
                    tracing::info!(code = e.code(), "server sign-out failed; signed out here")
                }
                Err(_) => tracing::info!("server sign-out timed out; signed out here"),
            }
        }
        self.forget(AuthState::SignedOut, None).map(|_| ())
    }

    /// Signs out on this device only (no server call).
    pub fn sign_out_local(&self) -> Result<(), ApiError> {
        self.forget(AuthState::SignedOut, None).map(|_| ())
    }

    // ----------------------------------------------------------------------------------------- connectivity

    /// `HEAD /healthz` with a short timeout: `Ok` when the server answers and is healthy, [`ApiError::Offline`] when
    /// it can't be reached, [`ApiError::Server`] (e.g. `503`) when it answers with an error.
    pub async fn probe(&self) -> Result<(), ApiError> {
        let resp = self
            .http
            .head(self.endpoint("/healthz"))
            .timeout(self.probe_timeout)
            .send()
            .await
            .map_err(network_error)?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(ApiError::Server {
                status: status.as_u16(),
                code: "unavailable".into(),
                message: "The sync server is not available right now.".into(),
            })
        }
    }

    // ------------------------------------------------------------------------------------------------- sync

    /// `POST /v1/sync/push` (at most [`crate::sync::BATCH_SIZE`] records).
    pub async fn push_records(&self, records: &[SyncRecord]) -> Result<PushResponse, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            records: &'a [SyncRecord],
        }
        let body = serde_json::to_vec(&Body { records })
            .map_err(|e| ApiError::Decode(format!("can't encode the records: {e}")))?;
        decode(
            self.authed(Method::POST, "/v1/sync/push", Some(body))
                .await?,
        )
        .await
    }

    /// `GET /v1/sync/pull?since=&limit=`.
    pub async fn pull_records(&self, since: i64, limit: usize) -> Result<PullResponse, ApiError> {
        let path = format!("/v1/sync/pull?since={since}&limit={limit}");
        decode(self.authed(Method::GET, &path, None).await?).await
    }
}

/// The sync engine's view: errors become [`TransportError`]s (see `From<ApiError>`).
impl SyncTransport for ApiClient {
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
        Box::pin(async move { self.push_records(records).await.map_err(Into::into) })
    }

    fn pull(
        &self,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'_, Result<PullResponse, TransportError>> {
        Box::pin(async move { self.pull_records(since, limit).await.map_err(Into::into) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_urls_are_normalized() {
        assert_eq!(
            normalize_server_url(" https://Workdesk.Example.com/ ").unwrap(),
            "https://workdesk.example.com"
        );
        assert_eq!(
            normalize_server_url("http://127.0.0.1:8790").unwrap(),
            "http://127.0.0.1:8790"
        );
        assert_eq!(
            normalize_server_url("https://example.com:443/sync/").unwrap(),
            "https://example.com/sync"
        );
        for bad in [
            "",
            "example.com",
            "ftp://example.com",
            "https://user:pw@example.com",
            "https://example.com/?a=1",
            "https://example.com/#x",
        ] {
            let e = normalize_server_url(bad).unwrap_err();
            assert_eq!(e.code(), "invalid_url", "{bad}");
            assert!(!e.to_string().contains("pw@"), "{e}");
        }
    }

    #[test]
    fn a_stored_refresh_token_means_signed_in() {
        let creds = Arc::new(MemoryCredentialStore::new());
        let client = ApiClient::new("https://example.com", creds.clone()).unwrap();
        assert_eq!(client.auth_state(), AuthState::SignedOut);
        creds.set("https://example.com", "refresh-SECRET").unwrap();
        let client = ApiClient::new("https://example.com/", creds).unwrap();
        assert_eq!(client.auth_state(), AuthState::SignedIn);
        assert_eq!(client.credential_key(), "https://example.com");
        let dbg = format!("{client:?}");
        assert!(!dbg.contains("SECRET"), "{dbg}");
    }
}
