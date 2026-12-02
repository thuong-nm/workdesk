//! Auto-update commands (see `crate::updater`).

use tauri::ipc::Channel;
use tauri::{AppHandle, State};

use crate::error::CmdResult;
use crate::updater::{UpdateInfo, UpdateProgress, UpdateSupport, UpdaterState};

/// Whether this build can update itself (installed release builds only).
#[tauri::command]
pub fn update_support(app: AppHandle) -> UpdateSupport {
    crate::updater::support(&app)
}

/// Checks the release feed; `None` = up to date.
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    state: State<'_, UpdaterState>,
) -> CmdResult<Option<UpdateInfo>> {
    Ok(state.check(&app).await?)
}

/// Downloads and verifies the update found by the last check; returns its version.
#[tauri::command]
pub async fn update_download(
    state: State<'_, UpdaterState>,
    on_progress: Channel<UpdateProgress>,
) -> CmdResult<String> {
    Ok(state.download(&on_progress).await?)
}

/// Installs the downloaded update and restarts Workdesk.
#[tauri::command]
pub fn update_install(app: AppHandle, state: State<'_, UpdaterState>) -> CmdResult<()> {
    Ok(state.install_and_restart(&app)?)
}
