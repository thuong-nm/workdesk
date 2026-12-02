//! Notices writes made by other processes (the MCP server) and tells the UI to reload.
//!
//! SQLite's `PRAGMA data_version` changes whenever another connection commits; polling it is a cheap read
//! with no file-system watcher (works the same on every OS and with WAL).

use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

/// Event the UI listens to (no payload).
pub const DATA_CHANGED: &str = "workdesk://data-changed";
const POLL: Duration = Duration::from_millis(400);

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("db-watcher".into())
        .spawn(move || {
            let mut last: Option<i64> = None;
            loop {
                std::thread::sleep(POLL);
                let state = app.state::<AppState>();
                let Ok(version) = state.with(|s| s.data_version()) else {
                    continue;
                };
                if last.is_some_and(|l| l != version) {
                    tracing::debug!("database changed by another process");
                    let _ = app.emit(DATA_CHANGED, ());
                }
                last = Some(version);
            }
        })
        .expect("spawn the database watcher");
}
