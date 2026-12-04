//! Account & sync commands (contract: docs/ipc.md → Account & sync) — thin wrappers over [`crate::profiles`]. None
//! of them is needed by the board, so a slow network never blocks local work. The UI never sees a token.

use tauri::State;
use workdesk_core::sync::SyncStatus;

use crate::error::CmdResult;
use crate::profiles::{AccountStatus, SignInResult};
use crate::state::AppState;

#[tauri::command]
pub async fn account_status(state: State<'_, AppState>) -> CmdResult<AccountStatus> {
    Ok(state.profiles.account_status().await)
}

#[tauri::command]
pub async fn account_providers(
    state: State<'_, AppState>,
    server_url: String,
) -> CmdResult<Vec<String>> {
    state.profiles.providers(&server_url).await
}

#[tauri::command]
pub async fn account_sign_in_google(
    state: State<'_, AppState>,
    server_url: String,
) -> CmdResult<SignInResult> {
    state.profiles.sign_in_google(&server_url).await
}

#[tauri::command]
pub async fn account_cancel_sign_in(state: State<'_, AppState>) -> CmdResult<()> {
    state.profiles.cancel_sign_in().await;
    Ok(())
}

#[tauri::command]
pub async fn account_finish_sign_in(
    state: State<'_, AppState>,
    import_local: bool,
) -> CmdResult<AccountStatus> {
    state.profiles.finish_sign_in(import_local).await
}

#[tauri::command]
pub async fn account_sign_out(state: State<'_, AppState>) -> CmdResult<AccountStatus> {
    state.profiles.sign_out().await
}

/// The account's picture: a `data:image/(png|jpeg|webp);base64,…` URL of at most 32 KB (D121).
#[tauri::command]
pub async fn account_set_avatar(
    state: State<'_, AppState>,
    avatar: String,
) -> CmdResult<AccountStatus> {
    state.profiles.set_avatar(Some(&avatar)).await
}

/// Back to the account's Google picture (D121).
#[tauri::command]
pub async fn account_remove_avatar(state: State<'_, AppState>) -> CmdResult<AccountStatus> {
    state.profiles.set_avatar(None).await
}

#[tauri::command]
pub async fn sync_status(state: State<'_, AppState>) -> CmdResult<SyncStatus> {
    Ok(state.profiles.sync_status())
}

#[tauri::command]
pub async fn sync_now(state: State<'_, AppState>) -> CmdResult<()> {
    state.profiles.sync_now().await;
    Ok(())
}
