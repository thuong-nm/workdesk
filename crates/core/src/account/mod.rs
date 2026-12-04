//! Account client: Sign in with Google, tokens and the sync calls (`docs/sync-protocol.md`).
//!
//! - Every request carries `Workdesk-Protocol: <n>` ([`crate::sync::PROTOCOL_VERSION`]); error answers become typed
//!   [`ApiError`]s (`426` → [`ApiError::UnsupportedProtocol`]).
//! - The access token lives in memory only. The refresh token goes through a [`CredentialStore`] (the OS keychain in
//!   the app) under the normalized server URL ([`ApiClient::credential_key`]). A client created while the store
//!   holds a refresh token is signed in and gets an access token on first use.
//! - Authorized calls refresh **once** on `401 unauthorized` and retry. Refreshes are single-flight: concurrent
//!   callers wait for the one in progress and reuse its token. Every refresh rotates the refresh token and the new
//!   one is stored at once.
//! - A refresh presents the credential store's refresh token when it holds one (the one in memory only when it holds
//!   none or can't be read): two app instances share the keychain, and the one that refreshed last rotated the
//!   token the other still remembers — presenting that stale one would make the server end the session for both.
//!   When the server rejects the token (`invalid_token` / `token_reused` / `unauthorized`) and the store now holds
//!   another one (rotated in between), the refresh is retried once with it. Then the credentials are deleted
//!   (unless the store holds a token that was never presented: another instance's newer sign-in), the state
//!   becomes [`AuthState::Expired`] and the call fails with [`ApiError::SignedOut`]. A refresh that answers for
//!   another account than the session's (the store now holds another account's sign-in) ends this session the
//!   same way and leaves the store to that sign-in.
//! - Signing out ([`ApiClient::sign_out_detached`], [`ApiClient::logout`]) forgets the session here at once; ending
//!   it on the server only uses the tokens captured at that moment, so it never touches a sign-in made meanwhile.
//! - Tokens, sign-in codes and PKCE verifiers never reach logs, `Debug` output or error messages.
//!
//! Use one client per server URL; sign out ([`ApiClient::logout`]) before signing in with another account.

pub mod credentials;
pub mod error;
pub mod google;
pub mod types;

use std::future::Future;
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
    BoxFuture, NotificationPage, ProjectList, PullResponse, PushResponse, Role, ServerInvite,
    ServerProject, SyncRecord, SyncTransport, TransportError, PROTOCOL_VERSION,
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
    /// How long ending the session on the server ([`ApiClient::logout`], [`ApiClient::sign_out_detached`]) may
    /// take before it is given up (the device is signed out anyway).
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
    /// The latest refresh token this client knows (also in the credential store, which is read first: another app
    /// instance may have rotated it). `None` = only in the store.
    refresh: Option<String>,
    /// Bumped by every sign-in and sign-out; a refresh started in an older epoch is discarded.
    epoch: u64,
    /// The account this client last had a session of (from a sign-in or a refresh; `None` until the first one).
    /// Kept after the session ends, so a later refresh never adopts another account's sign-in from the store.
    user_id: Option<String>,
    /// That account as the server last described it (sign-in, refresh, `me`).
    user: Option<User>,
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

/// Sends a request; any non-2xx answer becomes an [`ApiError`].
async fn send_request(rb: RequestBuilder) -> Result<Response, ApiError> {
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

/// Ends a session on the server with the tokens captured when this device signed out. Owns everything it needs and
/// never writes anything back to the client or its credential store.
struct Revocation {
    http: reqwest::Client,
    base: String,
    access: Option<String>,
    refresh: Option<String>,
    timeout: Duration,
}

impl Revocation {
    /// Best effort, at most `timeout`; failures are logged.
    async fn run(self) {
        if self.access.is_none() && self.refresh.is_none() {
            return;
        }
        match tokio::time::timeout(self.timeout, self.revoke()).await {
            Ok(Ok(())) => tracing::info!("the server ended the session"),
            Ok(Err(e)) => {
                tracing::info!(code = e.code(), "server sign-out failed; signed out here")
            }
            Err(_) => tracing::info!("server sign-out timed out; signed out here"),
        }
    }

    /// `POST /v1/auth/logout` with the access token; when there is none or the server refuses it, one refresh with
    /// the refresh token first (the new tokens serve only this logout).
    async fn revoke(&self) -> Result<(), ApiError> {
        if let Some(access) = &self.access {
            match self.logout_with(access).await {
                Err(ApiError::Unauthorized) if self.refresh.is_some() => {}
                other => return other,
            }
        }
        let Some(refresh) = &self.refresh else {
            return Err(ApiError::NotSignedIn);
        };
        let resp = send_request(
            self.http
                .post(format!("{}/v1/auth/refresh", self.base))
                .json(&RefreshBody {
                    refresh_token: refresh,
                }),
        )
        .await?;
        let tokens: Tokens = decode(resp).await?;
        self.logout_with(&tokens.access_token).await
    }

    async fn logout_with(&self, access: &str) -> Result<(), ApiError> {
        send_request(
            self.http
                .post(format!("{}/v1/auth/logout", self.base))
                .bearer_auth(access),
        )
        .await
        .map(|_| ())
    }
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
    ///
    /// A refresh that answers for another account than this session's (the credential store held another account's
    /// sign-in, made by another app instance sharing the keychain) stores the rotated token for that instance but
    /// ends this session ([`AuthState::Expired`], [`ApiError::SignedOut`]).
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
        if epoch.is_some()
            && s.user_id
                .as_deref()
                .is_some_and(|known| known != tokens.user.id)
        {
            tracing::warn!("the stored sign-in now belongs to another account; signed out here");
            Self::drop_tokens(&mut s);
            self.set_auth(AuthState::Expired);
            return Err(ApiError::SignedOut {
                reason: "another_account".into(),
            });
        }
        s.user_id = Some(tokens.user.id.clone());
        s.user = Some(tokens.user.clone());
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

    /// Drops the in-memory tokens and starts a new epoch (the caller holds the session lock and publishes the new
    /// state).
    fn drop_tokens(s: &mut Session) {
        s.epoch += 1;
        s.access = None;
        s.refresh = None;
    }

    /// Drops every token (memory and credential store) and switches to `state` (the caller holds the session lock).
    fn clear(&self, s: &mut Session, state: AuthState) -> Result<(), ApiError> {
        Self::drop_tokens(s);
        let deleted = self
            .creds
            .delete(&self.base)
            .map_err(|e| ApiError::Credentials(e.0));
        self.set_auth(state);
        deleted
    }

    /// Drops every token (memory and credential store) and switches to `state`; only if the session is still in
    /// `epoch` when given. Returns whether it did.
    fn forget(&self, state: AuthState, epoch: Option<u64>) -> Result<bool, ApiError> {
        let mut s = self.lock_session();
        if epoch.is_some_and(|e| e != s.epoch) {
            return Ok(false);
        }
        self.clear(&mut s, state).map(|()| true)
    }

    /// The server refused every refresh token in `presented`: ends the session here ([`AuthState::Expired`]) if it
    /// is still in `epoch`. The credential store entry is deleted unless it now holds a token that was never
    /// presented — another app instance's newer sign-in, which stays. Returns whether it ended the session.
    fn expire(&self, epoch: u64, presented: &[String]) -> Result<bool, ApiError> {
        let mut s = self.lock_session();
        if s.epoch != epoch {
            return Ok(false);
        }
        let foreign = matches!(self.creds.get(&self.base), Ok(Some(t)) if !presented.contains(&t));
        if foreign {
            Self::drop_tokens(&mut s);
            self.set_auth(AuthState::Expired);
            return Ok(true);
        }
        self.clear(&mut s, AuthState::Expired).map(|()| true)
    }

    /// The refresh token to present, and the session's epoch: the credential store's when it holds one (another app
    /// instance sharing the keychain may have rotated the token since this client last did; it is remembered in
    /// memory), else the one in memory.
    fn refresh_token(&self) -> Result<(u64, String), ApiError> {
        let mut s = self.lock_session();
        let token = match self.creds.get(&self.base) {
            Ok(Some(t)) => {
                s.refresh = Some(t.clone());
                Some(t)
            }
            Ok(None) => s.refresh.clone(),
            Err(e) if s.refresh.is_some() => {
                tracing::warn!("can't read the stored sign-in ({e}); using the one in memory");
                s.refresh.clone()
            }
            Err(e) => return Err(ApiError::Credentials(e.0)),
        };
        match token {
            Some(t) => Ok((s.epoch, t)),
            None => {
                if self.auth_state() == AuthState::SignedIn {
                    self.set_auth(AuthState::SignedOut);
                }
                Err(ApiError::NotSignedIn)
            }
        }
    }

    /// After the server refused the tokens in `presented`: the credential store's token when it is another one
    /// (another app instance rotated it in between) and the session is still in `epoch`; remembered in memory.
    fn newer_stored_token(&self, epoch: u64, presented: &[String]) -> Option<String> {
        let mut s = self.lock_session();
        if s.epoch != epoch {
            return None;
        }
        match self.creds.get(&self.base) {
            Ok(Some(t)) if !presented.contains(&t) => {
                s.refresh = Some(t.clone());
                Some(t)
            }
            _ => None,
        }
    }

    /// Sends a request; any non-2xx answer becomes an [`ApiError`].
    pub(crate) async fn send(&self, rb: RequestBuilder) -> Result<Response, ApiError> {
        send_request(rb).await
    }

    /// `POST /v1/auth/refresh` (see the module docs). The caller holds `refresh_lock`.
    async fn do_refresh(&self) -> Result<String, ApiError> {
        let (epoch, mut token) = self.refresh_token()?;
        let mut presented: Vec<String> = Vec::with_capacity(2);
        loop {
            let res = self
                .send(
                    self.http
                        .post(self.endpoint("/v1/auth/refresh"))
                        .json(&RefreshBody {
                            refresh_token: &token,
                        }),
                )
                .await;
            presented.push(token);
            // A sign-in or sign-out that happened meanwhile wins: its session (or none) is the answer.
            let current = || self.valid_access().ok_or(ApiError::NotSignedIn);
            match res {
                Ok(resp) => {
                    let tokens: Tokens = decode(resp).await?;
                    return match self.accept(&tokens, Some(epoch)) {
                        Ok(()) => Ok(tokens.access_token),
                        Err(e @ ApiError::SignedOut { .. }) => Err(e),
                        Err(_) => current(),
                    };
                }
                Err(
                    e @ (ApiError::InvalidToken | ApiError::TokenReused | ApiError::Unauthorized),
                ) => {
                    let reason = e.code();
                    if presented.len() == 1 {
                        if let Some(newer) = self.newer_stored_token(epoch, &presented) {
                            tracing::info!(
                                reason,
                                "the stored sign-in was renewed elsewhere; refreshing with it"
                            );
                            token = newer;
                            continue;
                        }
                    }
                    match self.expire(epoch, &presented) {
                        Ok(true) => {
                            tracing::warn!(reason, "the server ended the session; signed out")
                        }
                        Ok(false) => return current(),
                        Err(e) => tracing::warn!(reason, "signed out, but {e}"),
                    }
                    return Err(ApiError::SignedOut {
                        reason: reason.to_string(),
                    });
                }
                Err(e) => return Err(e),
            }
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
        let user = decode::<UserEnvelope>(resp).await?.user;
        let mut s = self.lock_session();
        if s.user_id.as_deref() == Some(user.id.as_str()) {
            s.user = Some(user.clone());
        }
        Ok(user)
    }

    /// `PUT /v1/me/avatar {avatar}` with `Some(data URL)` (the picture the account uploads), `DELETE /v1/me/avatar`
    /// with `None` (back to its Google picture; D121). Answers the account as the server now describes it, and keeps it
    /// as [`Self::user`].
    pub async fn set_avatar(&self, avatar: Option<&str>) -> Result<User, ApiError> {
        let resp = match avatar {
            Some(avatar) => {
                let body = serde_json::json!({ "avatar": avatar });
                self.authed(Method::PUT, "/v1/me/avatar", Some(json_body(&body)?))
                    .await?
            }
            None => self.authed(Method::DELETE, "/v1/me/avatar", None).await?,
        };
        let user = decode::<UserEnvelope>(resp).await?.user;
        let mut s = self.lock_session();
        if s.user_id.as_deref() == Some(user.id.as_str()) {
            s.user = Some(user.clone());
        }
        Ok(user)
    }

    /// The signed-in account as the server last described it (from the sign-in, the last refresh or [`Self::me`]);
    /// `None` before the first of them since the app started.
    pub fn user(&self) -> Option<User> {
        self.lock_session().user.clone()
    }

    /// Signs out and waits for the server: like [`ApiClient::sign_out_detached`], then ends the session on the
    /// server before returning (best effort, at most `logout_timeout`). Fails only when the credential store can't
    /// delete the token (the client is signed out anyway).
    pub async fn logout(&self) -> Result<(), ApiError> {
        let (forgotten, revocation) = self.sign_out_now();
        revocation.run().await;
        forgotten
    }

    /// Signs out on this device at once — the tokens are gone from memory and from the credential store and the
    /// state is [`AuthState::SignedOut`] when this returns — and returns the server half, to run in the background:
    /// `POST /v1/auth/logout` with the access token captured now (when there is none or the server refuses it, one
    /// refresh with the captured refresh token first), at most `logout_timeout`, failures logged. The future never
    /// touches this client or its credential store, so a sign-in made meanwhile keeps its session. A credential store
    /// that can't delete the token is logged (the client is signed out anyway).
    pub fn sign_out_detached(&self) -> impl Future<Output = ()> + Send + 'static {
        let (forgotten, revocation) = self.sign_out_now();
        if let Err(e) = forgotten {
            tracing::warn!("signed out, but {e}");
        }
        revocation.run()
    }

    /// Forgets the session (memory and credential store, [`AuthState::SignedOut`]) and captures what ending it on
    /// the server needs: the access token, and the refresh token (the store's, else the one in memory).
    fn sign_out_now(&self) -> (Result<(), ApiError>, Revocation) {
        let mut s = self.lock_session();
        let (access, refresh) = if self.auth_state() == AuthState::SignedIn {
            let refresh = match self.creds.get(&self.base) {
                Ok(Some(t)) => Some(t),
                _ => s.refresh.clone(),
            };
            (s.access.as_ref().map(|a| a.token.clone()), refresh)
        } else {
            (None, None)
        };
        let forgotten = self.clear(&mut s, AuthState::SignedOut);
        drop(s);
        let revocation = Revocation {
            http: self.http.clone(),
            base: self.base.clone(),
            access,
            refresh,
            timeout: self.logout_timeout,
        };
        (forgotten, revocation)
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

    /// `GET /v1/sync/pull?since=&limit=`: the personal workspace.
    pub async fn pull_records(&self, since: i64, limit: usize) -> Result<PullResponse, ApiError> {
        self.pull_workspace(None, since, limit).await
    }

    /// `GET /v1/sync/pull?since=&limit=&workspace=`: `workspace` `None` = the personal workspace, else a project
    /// ([`ApiError::NoSuchProject`] when this account is not a member of it).
    pub async fn pull_workspace(
        &self,
        workspace: Option<&str>,
        since: i64,
        limit: usize,
    ) -> Result<PullResponse, ApiError> {
        let mut path = format!("/v1/sync/pull?since={since}&limit={limit}");
        if let Some(ws) = workspace {
            path.push_str("&workspace=");
            path.push_str(&encode_segment(ws));
        }
        let resp =
            self.authed(Method::GET, &path, None)
                .await
                .map_err(|e| match (e, workspace) {
                    (ApiError::NotFound, Some(_)) => not_a_member(),
                    (e, _) => e,
                })?;
        decode(resp).await
    }

    /// `GET /v1/notifications?after=&limit=`: this account's events after the `seq` `after`, oldest first. A server
    /// from before the feed answers `404`, which reads as no events.
    pub async fn list_notifications(
        &self,
        after: i64,
        limit: usize,
    ) -> Result<NotificationPage, ApiError> {
        let path = format!("/v1/notifications?after={after}&limit={limit}");
        match self.authed(Method::GET, &path, None).await {
            Ok(resp) => decode(resp).await,
            Err(ApiError::NotFound) => Ok(NotificationPage::default()),
            Err(e) => Err(e),
        }
    }

    // --------------------------------------------------------------------------------------------- projects

    /// `GET /v1/projects`: the projects this account is a member of and the invitations to it.
    pub async fn list_projects(&self) -> Result<ProjectList, ApiError> {
        decode(self.authed(Method::GET, "/v1/projects", None).await?).await
    }

    /// `POST /v1/projects {id, name}`: registers a project created on this device (idempotent: the same id again
    /// answers the project as it is). [`ApiError::Conflict`] when the id is someone else's.
    pub async fn create_project(&self, id: &str, name: &str) -> Result<ServerProject, ApiError> {
        let body = json_body(&serde_json::json!({ "id": id, "name": name }))?;
        let resp = self
            .authed(Method::POST, "/v1/projects", Some(body))
            .await?;
        Ok(decode::<ProjectEnvelope>(resp).await?.project)
    }

    /// `DELETE /v1/projects/{id}` (owner): deletes the project for every member.
    pub async fn delete_project(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/v1/projects/{}", encode_segment(id));
        self.project_call(Method::DELETE, &path, None)
            .await
            .map(drop)
    }

    /// `POST /v1/projects/{id}/invites {email, role, locale}` (owner): invites an email address as a manager or a
    /// developer. A server set up for email sends the address a link to the project, in the language `locale` (the
    /// inviter's: `en`, `vi`, `zh`); [`SentInvite::emailed`] says whether one is on its way. Answers the pending
    /// invitation (the existing one, with the role given, when already invited; its email goes out again).
    pub async fn invite(
        &self,
        project: &str,
        email: &str,
        role: Role,
        locale: Option<&str>,
    ) -> Result<SentInvite, ApiError> {
        let path = format!("/v1/projects/{}/invites", encode_segment(project));
        let mut body = serde_json::json!({ "email": email, "role": role.as_str() });
        if let Some(locale) = locale.map(str::trim).filter(|l| !l.is_empty()) {
            body["locale"] = serde_json::Value::String(locale.to_string());
        }
        let resp = self
            .project_call(Method::POST, &path, Some(json_body(&body)?))
            .await?;
        let envelope = decode::<InviteEnvelope>(resp).await?;
        Ok(SentInvite {
            invite: envelope.invite,
            emailed: envelope.emailed,
        })
    }

    /// `PATCH /v1/projects/{id}/members/{user_id} {role}` (owner): makes a member a manager or a developer. Answers
    /// the project as the owner now sees it.
    pub async fn set_member_role(
        &self,
        project: &str,
        user_id: &str,
        role: Role,
    ) -> Result<ServerProject, ApiError> {
        let path = format!(
            "/v1/projects/{}/members/{}",
            encode_segment(project),
            encode_segment(user_id)
        );
        let body = json_body(&serde_json::json!({ "role": role.as_str() }))?;
        let resp = self.project_call(Method::PATCH, &path, Some(body)).await?;
        Ok(decode::<ProjectEnvelope>(resp).await?.project)
    }

    /// `DELETE /v1/projects/{id}/invites/{email}` (owner): cancels an invitation (also when there is none).
    pub async fn cancel_invite(&self, project: &str, email: &str) -> Result<(), ApiError> {
        let path = format!(
            "/v1/projects/{}/invites/{}",
            encode_segment(project),
            encode_segment(email.trim())
        );
        self.project_call(Method::DELETE, &path, None)
            .await
            .map(drop)
    }

    /// `POST /v1/projects/{id}/join`: accepts an invitation (joins as editor).
    pub async fn join_project(&self, project: &str) -> Result<ServerProject, ApiError> {
        let path = format!("/v1/projects/{}/join", encode_segment(project));
        let resp = self
            .authed(Method::POST, &path, None)
            .await
            .map_err(|e| match e {
                ApiError::NotFound => ApiError::NoSuchProject(
                    "There is no pending invitation to this project for your email address any more.".into(),
                ),
                e => e,
            })?;
        Ok(decode::<ProjectEnvelope>(resp).await?.project)
    }

    /// `POST /v1/projects/{id}/decline`: declines an invitation (also when there is none).
    pub async fn decline_project(&self, project: &str) -> Result<(), ApiError> {
        let path = format!("/v1/projects/{}/decline", encode_segment(project));
        self.authed(Method::POST, &path, None).await.map(drop)
    }

    /// `DELETE /v1/projects/{id}/members/{user_id}` (owner): removes an editor.
    pub async fn remove_member(&self, project: &str, user_id: &str) -> Result<(), ApiError> {
        let path = format!(
            "/v1/projects/{}/members/{}",
            encode_segment(project),
            encode_segment(user_id)
        );
        self.project_call(Method::DELETE, &path, None)
            .await
            .map(drop)
    }

    /// Leaves a project this account is an editor of (`DELETE /v1/projects/{id}/members/{own user id}`).
    pub async fn leave_project(&self, project: &str) -> Result<(), ApiError> {
        let me = match self.user() {
            Some(u) => u,
            None => self.me().await?,
        };
        self.remove_member(project, &me.id).await
    }

    /// An authorized call on a project route: `404` means the project is gone or this account is not a member.
    async fn project_call(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Response, ApiError> {
        self.authed(method, path, body).await.map_err(|e| match e {
            ApiError::NotFound => not_a_member(),
            e => e,
        })
    }
}

#[derive(serde::Deserialize)]
struct ProjectEnvelope {
    project: ServerProject,
}

#[derive(serde::Deserialize)]
struct InviteEnvelope {
    invite: ServerInvite,
    /// Protocol 4; an older server sends no email.
    #[serde(default)]
    emailed: bool,
}

/// An invitation the owner just made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentInvite {
    pub invite: ServerInvite,
    /// An email with a link to the project is on its way to the address.
    pub emailed: bool,
}

fn not_a_member() -> ApiError {
    ApiError::NoSuchProject(
        "That project no longer exists, or this account is no longer a member of it.".into(),
    )
}

fn json_body(v: &serde_json::Value) -> Result<Vec<u8>, ApiError> {
    serde_json::to_vec(v).map_err(|e| ApiError::Decode(format!("can't encode the request: {e}")))
}

/// Percent-encodes one path segment or query value (everything but the unreserved characters).
fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The sync engine's view: errors become [`TransportError`]s (see `From<ApiError>`).
impl SyncTransport for ApiClient {
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
        Box::pin(async move { self.push_records(records).await.map_err(Into::into) })
    }

    fn pull<'a>(
        &'a self,
        workspace: Option<&'a str>,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'a, Result<PullResponse, TransportError>> {
        Box::pin(async move {
            self.pull_workspace(workspace, since, limit)
                .await
                .map_err(Into::into)
        })
    }

    fn projects(&self) -> BoxFuture<'_, Result<ProjectList, TransportError>> {
        Box::pin(async move { self.list_projects().await.map_err(Into::into) })
    }

    fn register_project<'a>(
        &'a self,
        id: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<ServerProject, TransportError>> {
        Box::pin(async move { self.create_project(id, name).await.map_err(Into::into) })
    }

    fn delete_project<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            ApiClient::delete_project(self, id)
                .await
                .map_err(Into::into)
        })
    }

    fn notifications(&self, after: i64) -> BoxFuture<'_, Result<NotificationPage, TransportError>> {
        Box::pin(async move {
            self.list_notifications(after, crate::notifications::FETCH_PAGE)
                .await
                .map_err(Into::into)
        })
    }

    fn user(&self) -> Option<User> {
        ApiClient::user(self)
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
    fn path_segments_are_encoded() {
        assert_eq!(encode_segment("bo+x@example.com"), "bo%2Bx%40example.com");
        assert_eq!(encode_segment("a/b c"), "a%2Fb%20c");
        assert_eq!(
            encode_segment("0190a5d0-0000-7000-8000-000000000001"),
            "0190a5d0-0000-7000-8000-000000000001"
        );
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
