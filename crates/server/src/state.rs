//! Shared application state.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use sqlx::PgPool;

use crate::admin::GithubCache;
use crate::config::Config;
use crate::mail::Mailer;
use crate::security::{JwtKeys, RateLimiters};
use crate::stats::Visitors;

/// Cheap to clone; everything is behind `Arc`s.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
    pub jwt: Arc<JwtKeys>,
    pub limiters: Arc<RateLimiters>,
    /// Outgoing HTTPS (Google's token endpoint). Never follows redirects.
    pub http: reqwest::Client,
    /// Invitation emails (`SMTP_*`); `None` = the server sends no email.
    pub mailer: Option<Arc<Mailer>>,
    /// Today's website visitors, told apart in memory only ([`crate::stats`]).
    pub visitors: Arc<Visitors>,
    /// Release download counts for the admin page ([`crate::admin`]).
    pub github: Arc<GithubCache>,
}

impl AppState {
    pub fn new(config: Config, pool: PgPool) -> Self {
        // reqwest is built with `rustls-no-provider`: use ring, like sqlx's TLS. A provider already installed by
        // the embedding process is kept.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("workdesk-server/", env!("CARGO_PKG_VERSION")))
            .tls_certs_merge(bundled_roots().iter().cloned())
            .build()
            .unwrap_or_else(|err| {
                tracing::error!(error = %err, "cannot build the HTTPS client; using the defaults");
                reqwest::Client::new()
            });
        let mailer = config
            .mail
            .as_ref()
            .and_then(|mail| match Mailer::smtp(mail) {
                Ok(mailer) => Some(Arc::new(mailer)),
                Err(err) => {
                    tracing::error!(error = %err, "cannot set up SMTP; invitation emails are off");
                    None
                }
            });
        AppState {
            jwt: Arc::new(JwtKeys::new(&config.jwt_secret)),
            limiters: RateLimiters::new(config.rate_limits),
            config: Arc::new(config),
            pool,
            http,
            mailer,
            visitors: Arc::new(Visitors::default()),
            github: Arc::new(GithubCache::default()),
        }
    }
}

/// Mozilla's root certificates, trusted on top of the OS store (a minimal host may have no CA bundle).
fn bundled_roots() -> &'static [reqwest::Certificate] {
    static ROOTS: OnceLock<Vec<reqwest::Certificate>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|c| reqwest::Certificate::from_der(c).ok())
            .collect()
    })
}
