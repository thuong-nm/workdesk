//! Report commands — what happened on the tasks of every board in a range of time (contract: docs/ipc.md → Report;
//! DECISIONS D125).

use tauri::State;
use workdesk_core::report::{self, Activity, ActivityQuery};

use crate::error::CmdResult;
use crate::state::AppState;

/// The tasks something happened to between `query.from` (included) and `query.to` (excluded), board by board. The UI
/// decides the range (a local day, week or month, or the days the person picked).
#[tauri::command]
pub async fn report_activity(
    state: State<'_, AppState>,
    query: ActivityQuery,
) -> CmdResult<Activity> {
    state.with(|s| report::activity(s, &query))
}
