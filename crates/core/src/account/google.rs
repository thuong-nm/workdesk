//! Sign in with Google from the desktop (`docs/sync-protocol.md` → Sign in with Google). The server talks to Google
//! and holds the client secret; the app opens the browser at the server, receives a one-time code on a loopback
//! listener (`http://127.0.0.1:<port>/callback`) and exchanges it together with its PKCE verifier.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use url::Url;

use super::types::Tokens;
use super::{decode, ApiClient, ApiError, AuthSession};

/// How long the app waits for the browser part of the sign-in by default.
pub const GOOGLE_SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

/// The loopback path the server redirects to.
const CALLBACK_PATH: &str = "/callback";
/// A browser connection that sends nothing (a speculative pre-connect) is dropped after this.
const READ_TIMEOUT: Duration = Duration::from_secs(10);
/// Largest request head read from the browser.
const MAX_HEAD: usize = 16 * 1024;
/// PKCE / state alphabet: the URL "unreserved" characters.
const UNRESERVED: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

/// A random string of `len` characters from [`UNRESERVED`] (OS randomness, unbiased).
pub(crate) fn random_string(len: usize) -> Result<String, ApiError> {
    // 66 symbols: bytes ≥ 198 (= 3 × 66) are skipped so every symbol is equally likely.
    let limit = 3 * UNRESERVED.len();
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 64];
    while out.len() < len {
        getrandom::fill(&mut buf).map_err(|e| {
            ApiError::SignInFailed(format!(
                "Can't start the sign-in: the system has no randomness ({e})."
            ))
        })?;
        for &b in buf.iter().filter(|&&b| usize::from(b) < limit) {
            if out.len() == len {
                break;
            }
            out.push(char::from(UNRESERVED[usize::from(b) % UNRESERVED.len()]));
        }
    }
    Ok(out)
}

/// PKCE S256: base64url-no-pad(SHA-256(verifier)), 43 characters.
pub(crate) fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// The first `max` characters of `s` (the server limits `device_id` / `device_name`).
fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[derive(Serialize)]
struct ExchangeBody<'a> {
    code: &'a str,
    code_verifier: &'a str,
    device_id: &'a str,
    device_name: &'a str,
}

impl ApiClient {
    /// Signs in with Google.
    ///
    /// Opens `<server>/v1/auth/google/start?…` through `open_browser` (which gets the URL to show in the system
    /// browser), waits for the server's redirect to a loopback listener on `127.0.0.1` (requests whose `state` is
    /// not this sign-in's are answered and ignored), answers the browser with a small page, then exchanges the
    /// one-time code (`POST /v1/auth/google/exchange`). On success the client is signed in ([`AuthState::SignedIn`],
    /// refresh token stored) and the new session is returned.
    ///
    /// Fails with [`ApiError::Cancelled`] when `cancel` fires (or the user cancels on Google's page),
    /// [`ApiError::TimedOut`] after `timeout` without an answer from the browser ([`GOOGLE_SIGN_IN_TIMEOUT`] is the
    /// usual value), [`ApiError::EmailNotVerified`] / [`ApiError::SignInFailed`] for Google's refusals, and with the
    /// server's errors for the exchange (`invalid_token` when the code expired).
    ///
    /// [`AuthState::SignedIn`]: super::AuthState::SignedIn
    pub async fn sign_in_with_google<F>(
        &self,
        open_browser: F,
        device_id: &str,
        device_name: &str,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<AuthSession, ApiError>
    where
        F: FnOnce(&str) -> Result<(), String> + Send,
    {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|e| ApiError::SignInFailed(format!("Can't start the sign-in: {e}.")))?;
        let port = listener
            .local_addr()
            .map_err(|e| ApiError::SignInFailed(format!("Can't start the sign-in: {e}.")))?
            .port();
        let state = random_string(32)?;
        let verifier = random_string(64)?;
        let mut url = Url::parse(&self.endpoint("/v1/auth/google/start"))
            .map_err(|_| ApiError::InvalidUrl("it can't be used for the sign-in".into()))?;
        url.query_pairs_mut()
            .append_pair(
                "redirect_uri",
                &format!("http://127.0.0.1:{port}{CALLBACK_PATH}"),
            )
            .append_pair("state", &state)
            .append_pair("code_challenge", &pkce_challenge(&verifier))
            .append_pair("code_challenge_method", "S256");
        open_browser(url.as_str())
            .map_err(|e| ApiError::SignInFailed(format!("Can't open the browser: {e}")))?;

        let code = wait_for_redirect(listener, state, timeout, cancel).await?;

        let exchange = self.send(
            self.http
                .post(self.endpoint("/v1/auth/google/exchange"))
                .json(&ExchangeBody {
                    code: &code,
                    code_verifier: &verifier,
                    device_id: &clip(device_id, 64),
                    device_name: &clip(device_name, 100),
                }),
        );
        let resp = tokio::select! {
            r = exchange => r?,
            _ = cancel.cancelled() => return Err(ApiError::Cancelled),
        };
        let tokens: Tokens = decode(resp).await?;
        self.accept(&tokens, None)?;
        tracing::info!("signed in with Google");
        Ok(AuthSession::from(&tokens))
    }
}

/// What a callback request with the right `state` carried: the one-time code, or Google's refusal.
type Outcome = Result<String, ApiError>;

/// Accepts browser connections until one brings this sign-in's `state`, `cancel` fires or `timeout` passes. Each
/// connection is served on its own task (a silent pre-connect can't block the others); they all stop when this
/// returns.
async fn wait_for_redirect(
    listener: TcpListener,
    state: String,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Outcome {
    let (tx, mut rx) = mpsc::channel::<Outcome>(4);
    let mut connections = JoinSet::new();
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(ApiError::Cancelled),
            Some(outcome) = rx.recv() => return outcome,
            _ = &mut deadline => return Err(ApiError::TimedOut),
            accepted = listener.accept() => match accepted {
                Ok((sock, _)) => {
                    connections.spawn(serve_connection(sock, state.clone(), tx.clone()));
                }
                Err(e) => {
                    tracing::warn!("sign-in listener: {e}");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

/// Serves one browser request: `404` for other paths, a "this sign-in has expired" page for another `state`
/// (ignored), else the result page; then reports the outcome.
async fn serve_connection(mut sock: TcpStream, state: String, tx: mpsc::Sender<Outcome>) {
    let Ok(Some(target)) = tokio::time::timeout(READ_TIMEOUT, read_request_target(&mut sock)).await
    else {
        return;
    };
    let url = match target
        .strip_prefix('/')
        .and_then(|rest| Url::parse(&format!("http://127.0.0.1/{rest}")).ok())
    {
        Some(u) if u.path() == CALLBACK_PATH => u,
        _ => {
            respond(
                &mut sock,
                "404 Not Found",
                "text/plain; charset=utf-8",
                "Not found",
            )
            .await;
            return;
        }
    };
    let params: HashMap<String, String> = url.query_pairs().into_owned().collect();
    if params.get("state") != Some(&state) {
        tracing::info!("ignored a sign-in callback for another sign-in");
        respond_page(
            &mut sock,
            "400 Bad Request",
            "This sign-in has expired",
            "This page belongs to an earlier sign-in. Return to Workdesk and start again.",
        )
        .await;
        return;
    }
    let outcome = match (params.get("error"), params.get("code")) {
        (Some(error), _) => Err(redirect_error(error)),
        (None, Some(code)) if !code.is_empty() => Ok(code.clone()),
        _ => Err(ApiError::SignInFailed(
            "Google didn't return a sign-in. Try again.".into(),
        )),
    };
    let (heading, text) = match &outcome {
        Ok(_) => (
            "Signed in",
            "You can close this tab and return to Workdesk.",
        ),
        Err(ApiError::Cancelled) => (
            "Sign-in cancelled",
            "You can close this tab and return to Workdesk.",
        ),
        Err(ApiError::EmailNotVerified) => (
            "Sign-in not completed",
            "Your Google account's email address isn't verified. Verify it with Google, then sign in again \
             from Workdesk.",
        ),
        Err(_) => (
            "Sign-in not completed",
            "Google couldn't complete the sign-in. Return to Workdesk and try again.",
        ),
    };
    respond_page(&mut sock, "200 OK", heading, text).await;
    let _ = tx.send(outcome).await;
}

/// The error of an `?error=` redirect.
fn redirect_error(code: &str) -> ApiError {
    match code {
        "access_denied" => ApiError::Cancelled,
        "email_not_verified" => ApiError::EmailNotVerified,
        _ => ApiError::SignInFailed("Google couldn't complete the sign-in. Try again.".into()),
    }
}

/// Reads the request head and returns the target of a `GET` (e.g. `/callback?code=…`); `None` for anything else.
async fn read_request_target(sock: &mut TcpStream) -> Option<String> {
    let mut buf = vec![0u8; MAX_HEAD];
    let mut filled = 0;
    loop {
        let n = sock.read(&mut buf[filled..]).await.ok()?;
        if n == 0 {
            break;
        }
        filled += n;
        if buf[..filled].windows(4).any(|w| w == b"\r\n\r\n") || filled == buf.len() {
            break;
        }
    }
    let head = std::str::from_utf8(&buf[..filled]).ok()?;
    let mut parts = head.lines().next()?.split_whitespace();
    match (parts.next(), parts.next()) {
        (Some("GET"), Some(target)) => Some(target.to_string()),
        _ => None,
    }
}

async fn respond_page(sock: &mut TcpStream, status: &str, heading: &str, text: &str) {
    respond(
        sock,
        status,
        "text/html; charset=utf-8",
        &page(heading, text),
    )
    .await;
}

async fn respond(sock: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = sock.write_all(response.as_bytes()).await;
    let _ = sock.flush().await;
    let _ = sock.shutdown().await;
}

/// A small self-contained page (no external resources; static text only).
fn page(heading: &str, text: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{heading} · Workdesk</title><style>\
:root{{color-scheme:light dark}}\
body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:16px;\
box-sizing:border-box;background:#fbf7ee;color:#26221f;text-align:center;\
font:16px/1.5 system-ui,-apple-system,'Segoe UI',Roboto,sans-serif}}\
@media (prefers-color-scheme:dark){{body{{background:#22201d;color:#f3eee2}}}}\
main{{max-width:28rem}}h1{{font-size:1.5rem;margin:0 0 .5rem}}p{{margin:0}}\
</style></head><body><main><h1>{heading}</h1><p>{text}</p></main></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_strings_use_the_unreserved_alphabet() {
        let a = random_string(64).unwrap();
        let b = random_string(64).unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert!(a.bytes().all(|c| UNRESERVED.contains(&c)), "{a}");
    }

    #[test]
    fn pkce_challenge_matches_rfc_7636() {
        // RFC 7636, appendix B.
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn maps_redirect_errors() {
        assert_eq!(redirect_error("access_denied"), ApiError::Cancelled);
        assert_eq!(
            redirect_error("email_not_verified"),
            ApiError::EmailNotVerified
        );
        assert_eq!(redirect_error("provider_error").code(), "sign_in_failed");
    }

    #[test]
    fn device_fields_are_clipped() {
        assert_eq!(clip("abcdef", 3), "abc");
        assert_eq!(clip("Tâm's PC", 3), "Tâm");
    }
}
