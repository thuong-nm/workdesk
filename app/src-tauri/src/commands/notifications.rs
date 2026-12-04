//! Notification commands — the bell's lists, read across every board of the open database (contract: docs/ipc.md).
//! The "Due" tab is worked out from the tasks, nothing is stored about having seen it; the "General" tab lists what
//! the sync server recorded for this account (DECISIONS D111), with read marks kept on this device.

use tauri::State;
use workdesk_core::board::{self, DueTask};
use workdesk_core::notifications::{self, GeneralNotification};

use crate::error::CmdResult;
use crate::state::AppState;

/// The "Due" tab: tasks due on or before `until` (overdue first, then due `today`, then later), on the personal board
/// and every project. `today` and `until` are `YYYY-MM-DD` days in the person's own time zone (the UI decides them).
#[tauri::command]
pub async fn notifications_due(
    state: State<'_, AppState>,
    today: String,
    until: String,
) -> CmdResult<Vec<DueTask>> {
    state.with(|s| board::list_due_tasks(s, &today, &until))
}

/// The "General" tab: newest first (none on the local profile).
#[tauri::command]
pub async fn notifications_general(
    state: State<'_, AppState>,
) -> CmdResult<Vec<GeneralNotification>> {
    state.with(|s| notifications::list(s))
}

/// Marks General notifications read: those of `ids`, or all of them when `ids` is null.
#[tauri::command]
pub async fn notifications_mark_read(
    state: State<'_, AppState>,
    ids: Option<Vec<String>>,
) -> CmdResult<()> {
    state.with(|s| notifications::mark_read(s, ids.as_deref()))
}
