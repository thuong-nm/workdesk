//! `POST /v1/stats/event`: the website's anonymous counts for the admin page (DECISIONS D114).
//!
//! The website's script sends `{"type":"view","page":"/privacy"}` when a page opens and
//! `{"type":"download","os":"windows"}` when a download button is clicked (`navigator.sendBeacon`, so the body
//! arrives as `text/plain`). Only the pages of [`PAGES`] and the systems of [`DOWNLOAD_OS`] are counted; anything
//! else is dropped. The answer is always `204`, whatever happened, so the endpoint tells a caller nothing.
//!
//! What is stored: one number per UTC day and page, system, or visitors (`site_daily_counts`). Nothing that
//! identifies a person — no address, user agent, cookie or identifier. Visitors are told apart, for one day only, by
//! SHA-256(salt of the day ‖ IP ‖ user agent): the salt is random, kept in memory and replaced every day, and the
//! hashes stay in memory ([`Visitors`]), so after a restart a visitor of the same day is counted again. Requests
//! with `DNT: 1` or `Sec-GPC: 1`, user agents that call themselves bots, and requests over the per-IP rate limit
//! are not counted.

use std::collections::HashSet;
use std::sync::Mutex;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::USER_AGENT;
use axum::http::{HeaderMap, StatusCode};
use chrono::{NaiveDate, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::extract::ClientIp;
use crate::security::{random_bytes, Limited};
use crate::state::AppState;

/// The website's pages that are counted (`/index.html` counts as `/`, `/privacy.html` as `/privacy`, …).
pub const PAGES: [&str; 3] = ["/", "/privacy", "/invite"];
/// The download buttons' systems.
pub const DOWNLOAD_OS: [&str; 3] = ["windows", "macos", "linux"];
/// Larger bodies are not read.
const MAX_EVENT_BYTES: usize = 512;
/// Visitors told apart per day at most (bounds memory); later ones are not counted as visitors.
const MAX_VISITORS_PER_DAY: usize = 200_000;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Event {
    View { page: String },
    Download { os: String },
}

/// The counted page a path stands for.
pub fn normalize_page(path: &str) -> Option<&'static str> {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let path = path.strip_suffix(".html").unwrap_or(path);
    let path = match path.strip_suffix('/') {
        Some(rest) if !rest.is_empty() => rest,
        _ => path,
    };
    let path = if path == "/index" { "/" } else { path };
    PAGES.iter().copied().find(|page| *page == path)
}

/// Whether the request asks not to be counted, or comes from a self-declared robot.
fn not_counted(headers: &HeaderMap) -> bool {
    let is_one = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim() == "1")
    };
    if is_one("dnt") || is_one("sec-gpc") {
        return true;
    }
    let agent = headers
        .get(USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    agent.is_empty()
        || [
            "bot", "crawl", "spider", "headless", "preview", "curl", "wget", "python",
        ]
        .iter()
        .any(|word| agent.contains(word))
}

struct VisitorDay {
    day: NaiveDate,
    salt: [u8; 32],
    seen: HashSet<[u8; 16]>,
}

impl VisitorDay {
    fn new(day: NaiveDate) -> Self {
        VisitorDay {
            day,
            salt: random_bytes::<32>(),
            seen: HashSet::new(),
        }
    }
}

/// Today's visitors, as salted hashes in memory only (see the module docs).
pub struct Visitors {
    inner: Mutex<VisitorDay>,
}

impl Default for Visitors {
    fn default() -> Self {
        Visitors {
            inner: Mutex::new(VisitorDay::new(Utc::now().date_naive())),
        }
    }
}

impl Visitors {
    /// Whether (`ip`, `agent`) is seen for the first time on `day`. A new day forgets the previous one and its salt.
    pub fn first_visit(&self, day: NaiveDate, ip: &str, agent: &str) -> bool {
        let mut today = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if today.day != day {
            *today = VisitorDay::new(day);
        }
        if today.seen.len() >= MAX_VISITORS_PER_DAY {
            return false;
        }
        let mut hasher = Sha256::new();
        hasher.update(today.salt);
        hasher.update(ip.as_bytes());
        hasher.update([0]);
        hasher.update(agent.as_bytes());
        let digest = hasher.finalize();
        let mut key = [0u8; 16];
        key.copy_from_slice(&digest[..16]);
        today.seen.insert(key)
    }
}

async fn bump(pool: &PgPool, day: NaiveDate, metric: &str, key: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO site_daily_counts (day, metric, key, count) VALUES ($1, $2, $3, 1) \
         ON CONFLICT (day, metric, key) DO UPDATE SET count = site_daily_counts.count + 1",
    )
    .bind(day)
    .bind(metric)
    .bind(key)
    .execute(pool)
    .await?;
    Ok(())
}

/// `POST /v1/stats/event` → always `204`.
pub async fn event(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    if body.len() > MAX_EVENT_BYTES
        || not_counted(&headers)
        || state.limiters.check(Limited::StatsEvent, &ip).is_err()
    {
        return StatusCode::NO_CONTENT;
    }
    let Ok(event) = serde_json::from_slice::<Event>(&body) else {
        return StatusCode::NO_CONTENT;
    };
    let day = Utc::now().date_naive();
    let result = match event {
        Event::View { page } => match normalize_page(&page) {
            Some(page) => {
                let agent = headers
                    .get(USER_AGENT)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default();
                let first = state.visitors.first_visit(day, &ip, agent);
                match bump(&state.pool, day, "view", page).await {
                    Ok(()) if first => bump(&state.pool, day, "visitor", "").await,
                    other => other,
                }
            }
            None => Ok(()),
        },
        Event::Download { os } => match DOWNLOAD_OS.iter().find(|o| **o == os) {
            Some(os) => bump(&state.pool, day, "download", os).await,
            None => Ok(()),
        },
    };
    if let Err(err) = result {
        tracing::warn!(error = %err, "cannot store a website count");
    }
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn pages() {
        assert_eq!(normalize_page("/"), Some("/"));
        assert_eq!(normalize_page("/index.html"), Some("/"));
        assert_eq!(normalize_page("/privacy"), Some("/privacy"));
        assert_eq!(normalize_page("/privacy.html"), Some("/privacy"));
        assert_eq!(normalize_page("/privacy/"), Some("/privacy"));
        assert_eq!(normalize_page("/invite?x=1#abc"), Some("/invite"));
        for other in [
            "",
            "/admin",
            "/no-such-page",
            "https://evil.example/",
            "/privacy//",
        ] {
            assert_eq!(normalize_page(other), None, "{other}");
        }
    }

    #[test]
    fn events_parse() {
        assert!(matches!(
            serde_json::from_slice::<Event>(br#"{"type":"view","page":"/"}"#),
            Ok(Event::View { .. })
        ));
        assert!(matches!(
            serde_json::from_slice::<Event>(br#"{"type":"download","os":"linux"}"#),
            Ok(Event::Download { .. })
        ));
        assert!(serde_json::from_slice::<Event>(br#"{"type":"other"}"#).is_err());
    }

    #[test]
    fn opt_outs_and_robots() {
        let browser = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0 Safari/537.36";
        let mut h = HeaderMap::new();
        assert!(not_counted(&h), "no user agent");
        h.insert(USER_AGENT, HeaderValue::from_static(browser));
        assert!(!not_counted(&h));
        h.insert("dnt", HeaderValue::from_static("1"));
        assert!(not_counted(&h));
        h.remove("dnt");
        h.insert("sec-gpc", HeaderValue::from_static("1"));
        assert!(not_counted(&h));
        h.remove("sec-gpc");
        h.insert(
            USER_AGENT,
            HeaderValue::from_static("Mozilla/5.0 (compatible; Googlebot/2.1)"),
        );
        assert!(not_counted(&h));
    }

    #[test]
    fn visitors_are_told_apart_for_one_day() {
        let visitors = Visitors::default();
        let day = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert!(visitors.first_visit(day, "1.2.3.4", "A"));
        assert!(!visitors.first_visit(day, "1.2.3.4", "A"));
        assert!(visitors.first_visit(day, "1.2.3.4", "B"));
        assert!(visitors.first_visit(day, "1.2.3.5", "A"));
        let next = day.succ_opt().unwrap();
        assert!(visitors.first_visit(next, "1.2.3.4", "A"));
        assert!(!visitors.first_visit(next, "1.2.3.4", "A"));
    }
}
