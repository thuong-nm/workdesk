//! Notices writes made by other connections — the MCP server, and the sync engine after a pull — and tells the UI
//! to reload; when such a write changed the projects or the invitations, it also sends `workdesk://projects-changed`
//! ([`crate::profiles::Profiles::notice_outside_change`]), and new notification events the sync stored are announced
//! ([`crate::background::after_outside_change`]).
//!
//! SQLite's `PRAGMA data_version` changes whenever another connection commits; polling it is a cheap read
//! with no file-system watcher (works the same on every OS and with WAL). When the app switches database (sign-in,
//! sign-out) the store's generation changes and the new connection's value is taken as a fresh baseline, so the
//! switch itself (announced by `workdesk://profile-changed`) is not reported as a change.

use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

/// Event the UI listens to (no payload).
pub const DATA_CHANGED: &str = "workdesk://data-changed";
const POLL: Duration = Duration::from_millis(400);

/// Whether a new `(generation, data_version)` reading is an outside change since `last`.
fn changed(last: Option<(u64, i64)>, now: (u64, i64)) -> bool {
    last.is_some_and(|(generation, version)| generation == now.0 && version != now.1)
}

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("db-watcher".into())
        .spawn(move || {
            let mut last: Option<(u64, i64)> = None;
            loop {
                std::thread::sleep(POLL);
                let Some(now) = app.state::<AppState>().data_version() else {
                    continue;
                };
                if changed(last, now) {
                    tracing::debug!("database changed by another connection");
                    let _ = app.emit(DATA_CHANGED, ());
                    app.state::<AppState>().profiles.notice_outside_change();
                    crate::background::after_outside_change(&app);
                }
                last = Some(now);
            }
        })
        .expect("spawn the database watcher");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swapped_store_is_a_new_baseline() {
        assert!(!changed(None, (0, 3)));
        assert!(!changed(Some((0, 3)), (0, 3)));
        assert!(changed(Some((0, 3)), (0, 4)));
        // Another database after sign-in / sign-out: whatever its data_version, no data-changed.
        assert!(!changed(Some((0, 3)), (1, 7)));
        assert!(!changed(Some((1, 7)), (1, 7)));
        assert!(changed(Some((1, 7)), (1, 8)));
    }
}
