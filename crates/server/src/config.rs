//! Server configuration, read from environment variables (see the crate docs for the list).

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

/// Minimum accepted length of `JWT_SECRET`, in bytes.
pub const MIN_JWT_SECRET_LEN: usize = 32;
/// Default `BIND_ADDR`.
pub const DEFAULT_BIND_ADDR: SocketAddr =
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 8790));
/// Default PostgreSQL pool size.
pub const DEFAULT_DATABASE_MAX_CONNECTIONS: u32 = 10;

/// Google's authorization endpoint.
pub const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Google's token endpoint.
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Accepted `iss` values of Google ID tokens.
pub const GOOGLE_ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is required")]
    Missing(&'static str),
    #[error("{name} is invalid: {reason}")]
    Invalid { name: &'static str, reason: String },
}

fn invalid(name: &'static str, reason: impl Into<String>) -> ConfigError {
    ConfigError::Invalid {
        name,
        reason: reason.into(),
    }
}

/// "Sign in with Google": a Google OAuth client of type *Web application* whose authorized redirect URI is
/// `<PUBLIC_URL>/v1/auth/google/callback`. The endpoints and issuers are fields so tests can point them at a fake.
#[derive(Clone)]
pub struct GoogleConfig {
    pub client_id: String,
    pub client_secret: String,
    /// Authorization endpoint (default [`GOOGLE_AUTH_URL`]).
    pub auth_url: String,
    /// Token endpoint (default [`GOOGLE_TOKEN_URL`]).
    pub token_url: String,
    /// Accepted ID token issuers (default [`GOOGLE_ISSUERS`]).
    pub issuers: Vec<String>,
    /// Tests only (not read from the environment): fetch the account pictures from this origin instead of Google's
    /// picture host, keeping their path, e.g. `http://127.0.0.1:<port>/pictures`. Only a picture URL that passes the
    /// checks of [`crate::avatar::google_picture_url`] is fetched either way. Default `None`.
    pub picture_fetch_base: Option<String>,
}

impl GoogleConfig {
    /// Google's real endpoints and issuers.
    pub fn new(client_id: impl Into<String>, client_secret: impl Into<String>) -> Self {
        GoogleConfig {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            auth_url: GOOGLE_AUTH_URL.to_string(),
            token_url: GOOGLE_TOKEN_URL.to_string(),
            issuers: GOOGLE_ISSUERS.iter().map(|s| s.to_string()).collect(),
            picture_fetch_base: None,
        }
    }
}

impl fmt::Debug for GoogleConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleConfig")
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("auth_url", &self.auth_url)
            .field("token_url", &self.token_url)
            .field("issuers", &self.issuers)
            .field("picture_fetch_base", &self.picture_fetch_base)
            .finish()
    }
}

/// Requests per minute and client IP (docs/sync-protocol.md → Limits). Not read from the environment: the
/// defaults are the contract's values; tests and embedders may change them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimits {
    /// `GET /v1/auth/google/start`.
    pub google_start: u32,
    /// `GET /v1/auth/google/callback`.
    pub google_callback: u32,
    /// `POST /v1/auth/google/exchange`.
    pub google_exchange: u32,
    /// `POST /v1/auth/refresh`.
    pub refresh: u32,
    /// `POST /v1/admin/login` and `POST /v1/admin/password` (password guesses; not part of the sync contract).
    pub admin_login: u32,
    /// `POST /v1/stats/event` (the website's anonymous counts; over the limit they are dropped, not refused).
    pub stats_event: u32,
}

impl Default for RateLimits {
    fn default() -> Self {
        RateLimits {
            google_start: 20,
            google_callback: 20,
            google_exchange: 10,
            refresh: 30,
            admin_login: 5,
            stats_event: 60,
        }
    }
}

/// How the connection to the SMTP server is secured (`SMTP_TLS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpTls {
    /// `starttls` (the default): a plain connection that must be upgraded with STARTTLS. Port 587 by default.
    StartTls,
    /// `tls`: TLS from the first byte (SMTPS). Port 465 by default.
    Tls,
    /// `none`: no encryption at all, for a relay on the same host. Port 25 by default.
    None,
}

impl SmtpTls {
    /// The usual port of this mode.
    pub fn default_port(self) -> u16 {
        match self {
            SmtpTls::StartTls => 587,
            SmtpTls::Tls => 465,
            SmtpTls::None => 25,
        }
    }
}

/// Invitation emails (`SMTP_*`, DECISIONS D93). Without it ([`Config::mail`] `None`) the server sends no email and
/// invitations wait in the app as before.
#[derive(Clone)]
pub struct MailConfig {
    /// `SMTP_HOST`, e.g. `smtp.gmail.com`.
    pub host: String,
    /// `SMTP_PORT` (default: the TLS mode's usual port).
    pub port: u16,
    /// `SMTP_TLS`: `starttls` (default), `tls` or `none`.
    pub tls: SmtpTls,
    /// `SMTP_USERNAME` + `SMTP_PASSWORD` (both or neither); the password is used verbatim.
    pub credentials: Option<(String, String)>,
    /// `SMTP_FROM`, e.g. `Workdesk <noreply@example.com>`: the sender of every email.
    pub from: lettre::message::Mailbox,
}

impl fmt::Debug for MailConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field(
                "credentials",
                &self
                    .credentials
                    .as_ref()
                    .map(|(user, _)| (user, "<redacted>")),
            )
            .field("from", &self.from.to_string())
            .finish()
    }
}

impl MailConfig {
    /// Reads `SMTP_*` from the process environment: `Ok(None)` when `SMTP_HOST` is unset.
    pub fn from_env() -> Result<Option<Self>, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads `SMTP_*` through `lookup`. Empty values count as unset; error messages never contain the password.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Self>, ConfigError> {
        let get = |key: &str| {
            lookup(key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let Some(host) = get("SMTP_HOST") else {
            return Ok(None);
        };
        let tls = match get("SMTP_TLS")
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            None | Some("starttls") => SmtpTls::StartTls,
            Some("tls") | Some("ssl") | Some("smtps") => SmtpTls::Tls,
            Some("none") | Some("off") => SmtpTls::None,
            Some(_) => return Err(invalid("SMTP_TLS", "expected starttls, tls or none")),
        };
        let port = match get("SMTP_PORT") {
            Some(p) => p
                .parse::<u16>()
                .ok()
                .filter(|p| *p > 0)
                .ok_or_else(|| invalid("SMTP_PORT", "expected a port number, e.g. 587"))?,
            None => tls.default_port(),
        };
        // The password is used verbatim (an app password may contain spaces), only an empty one counts as unset.
        let password = lookup("SMTP_PASSWORD").filter(|v| !v.trim().is_empty());
        let credentials = match (get("SMTP_USERNAME"), password) {
            (None, None) => None,
            (Some(user), Some(password)) => Some((user, password)),
            (Some(_), None) => return Err(ConfigError::Missing("SMTP_PASSWORD")),
            (None, Some(_)) => return Err(ConfigError::Missing("SMTP_USERNAME")),
        };
        let from = get("SMTP_FROM")
            .ok_or(ConfigError::Missing("SMTP_FROM"))?
            .parse::<lettre::message::Mailbox>()
            .map_err(|_| {
                invalid(
                    "SMTP_FROM",
                    "expected an address, or a name and an address: Workdesk <noreply@example.com>",
                )
            })?;
        Ok(Some(MailConfig {
            host,
            port,
            tls,
            credentials,
            from,
        }))
    }
}

/// Runtime configuration. Build it with [`Config::from_env`] (the binary) or [`Config::new`] (tests, embedding).
#[derive(Clone)]
pub struct Config {
    /// `DATABASE_URL` — PostgreSQL connection string.
    pub database_url: String,
    /// `JWT_SECRET` — HS256 key of the access tokens (≥ [`MIN_JWT_SECRET_LEN`] bytes).
    pub jwt_secret: Vec<u8>,
    /// `BIND_ADDR` — listen address (default `127.0.0.1:8790`).
    pub bind_addr: SocketAddr,
    /// `PUBLIC_URL` — the externally visible base URL, no trailing slash. The Google redirect URI is
    /// `<public_url>/v1/auth/google/callback`.
    pub public_url: String,
    /// `GOOGLE_CLIENT_ID` + `GOOGLE_CLIENT_SECRET`; `None` = Google sign-in off (`providers: []`, Google routes 404).
    pub google: Option<GoogleConfig>,
    /// `TRUST_PROXY` — take the client IP from `X-Forwarded-For` / `X-Real-IP` (only behind a reverse proxy).
    pub trust_proxy: bool,
    /// Pool size (default [`DEFAULT_DATABASE_MAX_CONNECTIONS`]; not read from the environment).
    pub database_max_connections: u32,
    /// Per-IP rate limits (the contract's values by default).
    pub rate_limits: RateLimits,
    /// `SMTP_*`: invitation emails; `None` = the server sends no email.
    pub mail: Option<MailConfig>,
    /// `STATS_GITHUB_REPO` — `owner/name` of the GitHub repository whose release downloads the admin page shows
    /// (default [`DEFAULT_STATS_GITHUB_REPO`]; `none` = not asked). [`Config::new`] leaves it `None`.
    pub stats_github_repo: Option<String>,
}

/// Default `STATS_GITHUB_REPO`: where Workdesk's installers are published.
pub const DEFAULT_STATS_GITHUB_REPO: &str = "thuong-nm/workdesk";

/// `owner/name`, each part made of letters, digits, `-`, `_` and `.` (what GitHub allows).
fn is_github_repo(value: &str) -> bool {
    let part = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    matches!(value.split_once('/'), Some((owner, name)) if part(owner) && part(name))
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("jwt_secret", &"<redacted>")
            .field("bind_addr", &self.bind_addr)
            .field("public_url", &self.public_url)
            .field("google", &self.google)
            .field("trust_proxy", &self.trust_proxy)
            .field("database_max_connections", &self.database_max_connections)
            .field("rate_limits", &self.rate_limits)
            .field("mail", &self.mail)
            .field("stats_github_repo", &self.stats_github_repo)
            .finish()
    }
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads the configuration through `lookup` (used by [`Config::from_env`] and the unit tests). Empty values
    /// count as unset. Error messages never contain a secret's value.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |key: &str| {
            lookup(key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let database_url = get("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?;

        // Used verbatim (not trimmed).
        let jwt_secret = lookup("JWT_SECRET")
            .filter(|v| !v.trim().is_empty())
            .ok_or(ConfigError::Missing("JWT_SECRET"))?
            .into_bytes();
        if jwt_secret.len() < MIN_JWT_SECRET_LEN {
            return Err(invalid(
                "JWT_SECRET",
                format!(
                    "must be at least {MIN_JWT_SECRET_LEN} bytes (e.g. `openssl rand -base64 48`)"
                ),
            ));
        }

        let bind_addr = match get("BIND_ADDR") {
            Some(v) => v
                .parse::<SocketAddr>()
                .map_err(|_| invalid("BIND_ADDR", "expected <ip>:<port>, e.g. 127.0.0.1:8790"))?,
            None => DEFAULT_BIND_ADDR,
        };

        let google = match (get("GOOGLE_CLIENT_ID"), get("GOOGLE_CLIENT_SECRET")) {
            (None, None) => None,
            (Some(id), Some(secret)) => Some(GoogleConfig::new(id, secret)),
            (Some(_), None) => return Err(ConfigError::Missing("GOOGLE_CLIENT_SECRET")),
            (None, Some(_)) => return Err(ConfigError::Missing("GOOGLE_CLIENT_ID")),
        };

        let public_url = match get("PUBLIC_URL") {
            Some(u) => {
                let parsed =
                    url::Url::parse(&u).map_err(|_| invalid("PUBLIC_URL", "not a valid URL"))?;
                if !matches!(parsed.scheme(), "http" | "https")
                    || parsed.query().is_some()
                    || parsed.fragment().is_some()
                {
                    return Err(invalid(
                        "PUBLIC_URL",
                        "expected http(s)://host[:port][/path] without query or fragment",
                    ));
                }
                u.trim_end_matches('/').to_string()
            }
            // The Google redirect URI is built from it, so a guess is not good enough there.
            None if google.is_some() => return Err(ConfigError::Missing("PUBLIC_URL")),
            None => format!("http://{bind_addr}"),
        };

        let trust_proxy = match get("TRUST_PROXY")
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            None | Some("0") | Some("false") | Some("no") | Some("off") => false,
            Some("1") | Some("true") | Some("yes") | Some("on") => true,
            Some(_) => return Err(invalid("TRUST_PROXY", "expected true or false")),
        };

        let mail = MailConfig::from_lookup(&lookup)?;

        let stats_github_repo = match get("STATS_GITHUB_REPO") {
            None => Some(DEFAULT_STATS_GITHUB_REPO.to_string()),
            Some(v) if matches!(v.to_ascii_lowercase().as_str(), "none" | "off") => None,
            Some(v) if is_github_repo(&v) => Some(v),
            Some(_) => {
                return Err(invalid(
                    "STATS_GITHUB_REPO",
                    "expected owner/name (e.g. thuong-nm/workdesk) or none",
                ))
            }
        };

        Ok(Config {
            database_url,
            jwt_secret,
            bind_addr,
            public_url,
            google,
            trust_proxy,
            database_max_connections: DEFAULT_DATABASE_MAX_CONNECTIONS,
            rate_limits: RateLimits::default(),
            mail,
            stats_github_repo,
        })
    }

    /// A configuration for tests / embedding: Google, email and GitHub download counts off, no proxy, default
    /// limits, bound to `127.0.0.1:0`.
    pub fn new(
        database_url: impl Into<String>,
        jwt_secret: impl Into<Vec<u8>>,
        public_url: impl Into<String>,
    ) -> Self {
        Config {
            database_url: database_url.into(),
            jwt_secret: jwt_secret.into(),
            bind_addr: SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)),
            public_url: public_url.into().trim_end_matches('/').to_string(),
            google: None,
            trust_proxy: false,
            database_max_connections: DEFAULT_DATABASE_MAX_CONNECTIONS,
            rate_limits: RateLimits::default(),
            mail: None,
            stats_github_repo: None,
        }
    }

    /// `<public_url>/v1/auth/google/callback` — the redirect URI registered with Google.
    pub fn google_redirect_uri(&self) -> String {
        format!("{}/v1/auth/google/callback", self.public_url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    fn cfg(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|k| map.get(k).cloned())
    }

    #[test]
    fn requires_database_url_and_a_long_secret() {
        assert!(matches!(
            cfg(&[]),
            Err(ConfigError::Missing("DATABASE_URL"))
        ));
        assert!(matches!(
            cfg(&[("DATABASE_URL", "postgres://x")]),
            Err(ConfigError::Missing("JWT_SECRET"))
        ));
        let err = cfg(&[
            ("DATABASE_URL", "postgres://x"),
            ("JWT_SECRET", "too-short-secret"),
        ])
        .unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Invalid {
                name: "JWT_SECRET",
                ..
            }
        ));
        assert!(!err.to_string().contains("too-short-secret"));
    }

    #[test]
    fn defaults() {
        let c = cfg(&[("DATABASE_URL", "postgres://x"), ("JWT_SECRET", SECRET)]).unwrap();
        assert_eq!(c.bind_addr, "127.0.0.1:8790".parse().unwrap());
        assert_eq!(c.public_url, "http://127.0.0.1:8790");
        assert!(c.google.is_none());
        assert!(!c.trust_proxy);
        assert_eq!(c.rate_limits, RateLimits::default());
        assert!(c.mail.is_none());
        assert_eq!(
            c.stats_github_repo.as_deref(),
            Some(DEFAULT_STATS_GITHUB_REPO)
        );
        let dbg = format!("{c:?}");
        assert!(!dbg.contains(SECRET) && !dbg.contains("postgres://x"));
    }

    #[test]
    fn stats_github_repo() {
        let base = [("DATABASE_URL", "postgres://x"), ("JWT_SECRET", SECRET)];
        let repo = |v: &str| cfg(&[base[0], base[1], ("STATS_GITHUB_REPO", v)]);
        assert_eq!(
            repo("someone/fork.rs")
                .unwrap()
                .stats_github_repo
                .as_deref(),
            Some("someone/fork.rs")
        );
        assert_eq!(repo("none").unwrap().stats_github_repo, None);
        assert_eq!(repo("OFF").unwrap().stats_github_repo, None);
        for bad in ["workdesk", "a/b/c", "a/", "/b", "a b/c", "a/b?x=1"] {
            assert!(
                matches!(
                    repo(bad),
                    Err(ConfigError::Invalid {
                        name: "STATS_GITHUB_REPO",
                        ..
                    })
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn google_needs_both_values_and_a_public_url() {
        let base = [("DATABASE_URL", "postgres://x"), ("JWT_SECRET", SECRET)];
        let c = cfg(&[
            base[0],
            base[1],
            ("GOOGLE_CLIENT_ID", "id.apps.googleusercontent.com"),
            ("GOOGLE_CLIENT_SECRET", "GOCSPX-not-a-real-secret"),
            ("PUBLIC_URL", "https://sync.example.com/"),
            ("BIND_ADDR", "127.0.0.1:9000"),
            ("TRUST_PROXY", "true"),
        ])
        .unwrap();
        let g = c.google.clone().unwrap();
        assert_eq!(g.token_url, GOOGLE_TOKEN_URL);
        assert_eq!(g.issuers, GOOGLE_ISSUERS);
        assert_eq!(c.public_url, "https://sync.example.com");
        assert_eq!(
            c.google_redirect_uri(),
            "https://sync.example.com/v1/auth/google/callback"
        );
        assert_eq!(c.bind_addr.port(), 9000);
        assert!(c.trust_proxy);
        assert!(!format!("{c:?}").contains("GOCSPX-not-a-real-secret"));

        assert!(matches!(
            cfg(&[base[0], base[1], ("GOOGLE_CLIENT_ID", "id")]),
            Err(ConfigError::Missing("GOOGLE_CLIENT_SECRET"))
        ));
        assert!(matches!(
            cfg(&[base[0], base[1], ("GOOGLE_CLIENT_SECRET", "s")]),
            Err(ConfigError::Missing("GOOGLE_CLIENT_ID"))
        ));
        assert!(matches!(
            cfg(&[
                base[0],
                base[1],
                ("GOOGLE_CLIENT_ID", "id"),
                ("GOOGLE_CLIENT_SECRET", "s")
            ]),
            Err(ConfigError::Missing("PUBLIC_URL"))
        ));
    }

    #[test]
    fn invalid_values() {
        let base = [("DATABASE_URL", "postgres://x"), ("JWT_SECRET", SECRET)];
        for (key, bad) in [
            ("BIND_ADDR", "localhost"),
            ("PUBLIC_URL", "ftp://example.com"),
            ("PUBLIC_URL", "https://example.com/?x=1"),
            ("TRUST_PROXY", "maybe"),
        ] {
            let err = cfg(&[base[0], base[1], (key, bad)]).unwrap_err();
            assert!(
                matches!(err, ConfigError::Invalid { name, .. } if name == key),
                "{key}={bad}: {err}"
            );
        }
    }

    #[test]
    fn smtp_settings() {
        let base = [("DATABASE_URL", "postgres://x"), ("JWT_SECRET", SECRET)];
        let c = cfg(&[
            base[0],
            base[1],
            ("SMTP_HOST", "smtp.example.com"),
            ("SMTP_USERNAME", "sender@example.com"),
            ("SMTP_PASSWORD", "abcd efgh ijkl mnop"),
            ("SMTP_FROM", "Workdesk <sender@example.com>"),
        ])
        .unwrap();
        let mail = c.mail.clone().expect("mail");
        assert_eq!(mail.host, "smtp.example.com");
        assert_eq!((mail.tls, mail.port), (SmtpTls::StartTls, 587));
        assert_eq!(
            mail.credentials,
            Some(("sender@example.com".into(), "abcd efgh ijkl mnop".into()))
        );
        assert_eq!(mail.from.name.as_deref(), Some("Workdesk"));
        assert_eq!(mail.from.email.to_string(), "sender@example.com");
        assert!(!format!("{c:?}").contains("abcd efgh"));

        let tls = cfg(&[
            base[0],
            base[1],
            ("SMTP_HOST", "smtp.example.com"),
            ("SMTP_TLS", "TLS"),
            ("SMTP_FROM", "noreply@example.com"),
        ])
        .unwrap()
        .mail
        .unwrap();
        assert_eq!(
            (tls.tls, tls.port, tls.credentials),
            (SmtpTls::Tls, 465, None)
        );

        for (vars, name) in [
            (vec![("SMTP_HOST", "h")], "SMTP_FROM"),
            (
                vec![
                    ("SMTP_HOST", "h"),
                    ("SMTP_FROM", "a@b.c"),
                    ("SMTP_USERNAME", "u"),
                ],
                "SMTP_PASSWORD",
            ),
            (
                vec![
                    ("SMTP_HOST", "h"),
                    ("SMTP_FROM", "a@b.c"),
                    ("SMTP_PASSWORD", "p"),
                ],
                "SMTP_USERNAME",
            ),
        ] {
            let mut all = vec![base[0], base[1]];
            all.extend(vars);
            assert!(
                matches!(cfg(&all), Err(ConfigError::Missing(n)) if n == name),
                "{name}"
            );
        }
        for (key, bad) in [
            ("SMTP_TLS", "maybe"),
            ("SMTP_PORT", "0"),
            ("SMTP_PORT", "smtp"),
            ("SMTP_FROM", "not an address"),
        ] {
            let mut all = vec![base[0], base[1], ("SMTP_HOST", "h"), ("SMTP_FROM", "a@b.c")];
            all.retain(|(k, _)| *k != key);
            all.push((key, bad));
            let err = cfg(&all).unwrap_err();
            assert!(
                matches!(err, ConfigError::Invalid { name, .. } if name == key),
                "{key}={bad}: {err}"
            );
        }
    }
}
