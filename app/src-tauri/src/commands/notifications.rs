//! Notification commands — the bell's lists, read across every board of the open database (contract: docs/ipc.md).
//! In-app only: nothing is sent to the system, and nothing is stored about having been seen.

use tauri::State;
use workdesk_core::board::{self, DueTask};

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
