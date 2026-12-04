//! Opaque tokens (random + SHA-256), access tokens (JWT HS256) and per-IP rate limiting.

use std::num::NonZeroU32;
use std::sync::Arc;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use governor::clock::Clock;
use governor::{DefaultKeyedRateLimiter, Quota, RateLimiter};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::config::RateLimits;
use crate::error::ApiError;

/// Access token lifetime (15 minutes).
pub const ACCESS_TOKEN_TTL_SECS: i64 = 15 * 60;
/// Refresh token lifetime (30 days, from its issue; every refresh issues a new one).
pub const REFRESH_TOKEN_TTL_DAYS: i64 = 30;

// ---------------------------------------------------------------------------------------------------------------
// Opaque tokens
// ---------------------------------------------------------------------------------------------------------------

/// `N` random bytes from the OS.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    // The OS RNG failing is not recoverable; nothing sensible can be issued without it.
    getrandom::fill(&mut bytes).unwrap_or_else(|err| panic!("OS random number generator: {err}"));
    bytes
}

/// 32 random bytes, base64url without padding (43 characters): refresh tokens, one-time codes, OAuth states.
pub fn random_token() -> String {
    URL_SAFE_NO_PAD.encode(random_bytes::<32>())
}

/// SHA-256 of a token — what the database stores.
pub fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// PKCE S256 challenge: base64url-no-pad(SHA-256(verifier)).
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

// ---------------------------------------------------------------------------------------------------------------
// Access tokens (JWT)
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    sid: String,
    iat: i64,
    exp: i64,
}

/// HS256 signing / verification keys for access tokens.
pub struct JwtKeys {
    encoding: EncodingKey,
    decoding: DecodingKey,
    validation: Validation,
}

impl JwtKeys {
    pub fn new(secret: &[u8]) -> Self {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        validation.validate_exp = true;
        validation.set_required_spec_claims(&["exp", "sub"]);
        JwtKeys {
            encoding: EncodingKey::from_secret(secret),
            decoding: DecodingKey::from_secret(secret),
            validation,
        }
    }

    /// Issues an access token for (user, session), valid for [`ACCESS_TOKEN_TTL_SECS`].
    pub fn issue(&self, user_id: Uuid, session_id: Uuid) -> Result<String, ApiError> {
        let now = chrono::Utc::now().timestamp();
        let claims = Claims {
            sub: user_id.to_string(),
            sid: session_id.to_string(),
            iat: now,
            exp: now + ACCESS_TOKEN_TTL_SECS,
        };
        jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)
            .map_err(ApiError::internal)
    }

    /// Verifies signature and expiry; returns `(user_id, session_id)`. Revocation is checked by the caller.
    pub fn verify(&self, token: &str) -> Result<(Uuid, Uuid), ApiError> {
        let data = jsonwebtoken::decode::<Claims>(token, &self.decoding, &self.validation)
            .map_err(|_| ApiError::Unauthorized)?;
        let user_id = Uuid::parse_str(&data.claims.sub).map_err(|_| ApiError::Unauthorized)?;
        let session_id = Uuid::parse_str(&data.claims.sid).map_err(|_| ApiError::Unauthorized)?;
        Ok((user_id, session_id))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Rate limiting
// ---------------------------------------------------------------------------------------------------------------

type Limiter = DefaultKeyedRateLimiter<String>;

/// The rate-limited endpoints (each has its own per-IP buckets).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limited {
    GoogleStart,
    GoogleCallback,
    GoogleExchange,
    Refresh,
    AdminLogin,
    StatsEvent,
}

/// Keyed GCRA limiters: `n` requests per minute per client IP, bursts of up to `n`.
pub struct RateLimiters {
    google_start: Limiter,
    google_callback: Limiter,
    google_exchange: Limiter,
    refresh: Limiter,
    admin_login: Limiter,
    stats_event: Limiter,
}

fn per_minute(n: u32) -> Limiter {
    RateLimiter::keyed(Quota::per_minute(
        NonZeroU32::new(n).unwrap_or(NonZeroU32::MIN),
    ))
}

impl RateLimiters {
    pub fn new(limits: RateLimits) -> Arc<Self> {
        Arc::new(RateLimiters {
            google_start: per_minute(limits.google_start),
            google_callback: per_minute(limits.google_callback),
            google_exchange: per_minute(limits.google_exchange),
            refresh: per_minute(limits.refresh),
            admin_login: per_minute(limits.admin_login),
            stats_event: per_minute(limits.stats_event),
        })
    }

    fn limiter(&self, which: Limited) -> &Limiter {
        match which {
            Limited::GoogleStart => &self.google_start,
            Limited::GoogleCallback => &self.google_callback,
            Limited::GoogleExchange => &self.google_exchange,
            Limited::Refresh => &self.refresh,
            Limited::AdminLogin => &self.admin_login,
            Limited::StatsEvent => &self.stats_event,
        }
    }

    /// Counts one request from `ip`; `Err(RateLimited)` with the wait in whole seconds (≥ 1) when over the limit.
    pub fn check(&self, which: Limited, ip: &str) -> Result<(), ApiError> {
        let limiter = self.limiter(which);
        match limiter.check_key(&ip.to_string()) {
            Ok(()) => Ok(()),
            Err(not_until) => {
                let wait = not_until.wait_time_from(limiter.clock().now());
                let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
                Err(ApiError::RateLimited {
                    retry_after_secs: secs.max(1),
                })
            }
        }
    }

    /// Drops buckets that are back to full capacity (called periodically to bound memory).
    pub fn retain_recent(&self) {
        for limiter in [
            &self.google_start,
            &self.google_callback,
            &self.google_exchange,
            &self.refresh,
            &self.admin_login,
            &self.stats_event,
        ] {
            limiter.retain_recent();
            limiter.shrink_to_fit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_and_hashed() {
        let a = random_token();
        assert_ne!(a, random_token());
        assert_eq!(a.len(), 43);
        assert_eq!(hash_token(&a).len(), 32);
        assert_eq!(hash_token(&a), hash_token(&a));
    }

    #[test]
    fn pkce_matches_rfc7636() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn jwt_roundtrip_tamper_and_expiry() {
        let secret = b"0123456789abcdef0123456789abcdef";
        let keys = JwtKeys::new(secret);
        let (u, s) = (Uuid::new_v4(), Uuid::new_v4());
        let token = keys.issue(u, s).unwrap();
        assert_eq!(keys.verify(&token).unwrap(), (u, s));
        let other = JwtKeys::new(b"another-secret-another-secret-xx");
        assert!(matches!(other.verify(&token), Err(ApiError::Unauthorized)));
        assert!(matches!(
            keys.verify("garbage"),
            Err(ApiError::Unauthorized)
        ));

        let expired = Claims {
            sub: u.to_string(),
            sid: s.to_string(),
            iat: 1,
            exp: 2,
        };
        let token = jsonwebtoken::encode(
            &Header::new(Algorithm::HS256),
            &expired,
            &EncodingKey::from_secret(secret),
        )
        .unwrap();
        assert!(matches!(keys.verify(&token), Err(ApiError::Unauthorized)));
    }

    #[test]
    fn rate_limiter_blocks_after_quota() {
        let limiters = RateLimiters::new(RateLimits::default());
        for _ in 0..10 {
            limiters.check(Limited::GoogleExchange, "1.2.3.4").unwrap();
        }
        match limiters.check(Limited::GoogleExchange, "1.2.3.4") {
            Err(ApiError::RateLimited { retry_after_secs }) => {
                assert!((1..=60).contains(&retry_after_secs))
            }
            other => panic!("expected rate limit, got {other:?}"),
        }
        // Other IPs and other endpoints are independent.
        limiters.check(Limited::GoogleExchange, "1.2.3.5").unwrap();
        limiters.check(Limited::Refresh, "1.2.3.4").unwrap();
    }
}
