//! Moves finished tasks nobody touched for some days to the trash ([`workdesk_core::board::auto_trash_done`],
//! DECISIONS D137): soon after start, then every hour, also while the window is hidden in the tray.

use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use workdesk_core::{board, now_ms};

use crate::state::AppState;
use crate::watcher::DATA_CHANGED;

/// How often to look whether a clean-up is due; also the wait before trying again when the account has not synced.
const CHECK: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(60 * 60);

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut done_at: Option<Instant> = None;
        loop {
            tokio::time::sleep(CHECK).await;
            if done_at.is_none_or(|at| at.elapsed() >= EVERY) && run(&app) {
                done_at = Some(Instant::now());
            }
        }
    });
}

/// Whether the clean-up ran; if not, it is tried again at the next check.
fn run(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let last_sync_at = state.profiles.sync_status().last_sync_at;
    match state.with(|s| board::auto_trash_done(s, now_ms(), last_sync_at)) {
        Ok(Some(moved)) => {
            // The watcher only reports other connections' writes.
            if moved > 0 {
                if let Err(e) = app.emit(DATA_CHANGED, ()) {
                    tracing::warn!("can't send {DATA_CHANGED}: {e}");
                }
            }
            true
        }
        Ok(None) => false,
        Err(e) => {
            tracing::warn!("can't clean up the finished tasks: {}", e.message);
            true
        }
    }
}
