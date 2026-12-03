//! Projects commands (contract: docs/ipc.md → Projects): shared boards of the account database. Listing, creating,
//! renaming and choosing the current project are local (`workdesk_core::projects`); membership is a server call
//! followed by a sync ([`crate::profiles`]). In the local profile every command but `projects_list`,
//! `projects_current`, `projects_set_current` (which only know the personal board there) and `projects_invitations`
//! (always empty there) fails with `needs_account`.

use tauri::State;
use workdesk_core::projects::{self, Invitation, Project, ProjectPatch};

use crate::error::CmdResult;
use crate::profiles::SentInvite;
use crate::state::AppState;

#[tauri::command]
pub async fn projects_list(state: State<'_, AppState>) -> CmdResult<Vec<Project>> {
    state.with(|s| projects::list_projects(s))
}

#[tauri::command]
pub async fn projects_current(state: State<'_, AppState>) -> CmdResult<Project> {
    state.with(|s| projects::current_project(s))
}

#[tauri::command]
pub async fn projects_set_current(
    state: State<'_, AppState>,
    project: String,
) -> CmdResult<Project> {
    state.with(|s| projects::set_current_project(s, &project))
}

#[tauri::command]
pub async fn projects_create(
    state: State<'_, AppState>,
    name: String,
    code: String,
    icon: Option<String>,
) -> CmdResult<Project> {
    let project = state.with_account(|s| {
        projects::create_project(s, &name, &code, icon.as_deref().unwrap_or(""))
    })?;
    // Registered on the server (and so shareable) by the next sync: now rather than a few seconds later.
    state.profiles.sync_now().await;
    Ok(project)
}

#[tauri::command]
pub async fn projects_rename(
    state: State<'_, AppState>,
    project: String,
    name: String,
) -> CmdResult<Project> {
    state.with_account(|s| projects::rename_project(s, &project, &name))
}

/// Changes a project's name, code and/or icon (owner only).
#[tauri::command]
pub async fn projects_update(
    state: State<'_, AppState>,
    project: String,
    changes: ProjectPatch,
) -> CmdResult<Project> {
    state.with_account(|s| projects::update_project(s, &project, changes))
}

#[tauri::command]
pub async fn projects_delete(state: State<'_, AppState>, project: String) -> CmdResult<()> {
    state.profiles.delete_project(&project).await
}

#[tauri::command]
pub async fn projects_invite(
    state: State<'_, AppState>,
    project: String,
    email: String,
    role: Option<String>,
    locale: Option<String>,
) -> CmdResult<SentInvite> {
    state
        .profiles
        .invite(&project, &email, role.as_deref(), locale.as_deref())
        .await
}

#[tauri::command]
pub async fn projects_set_member_role(
    state: State<'_, AppState>,
    project: String,
    member: String,
    role: String,
) -> CmdResult<()> {
    state
        .profiles
        .set_member_role(&project, &member, &role)
        .await
}

#[tauri::command]
pub async fn projects_cancel_invite(
    state: State<'_, AppState>,
    project: String,
    email: String,
) -> CmdResult<()> {
    state.profiles.cancel_invite(&project, &email).await
}

#[tauri::command]
pub async fn projects_remove_member(
    state: State<'_, AppState>,
    project: String,
    member: String,
) -> CmdResult<()> {
    state.profiles.remove_member(&project, &member).await
}

#[tauri::command]
pub async fn projects_leave(state: State<'_, AppState>, project: String) -> CmdResult<()> {
    state.profiles.leave_project(&project).await
}

#[tauri::command]
pub async fn projects_invitations(state: State<'_, AppState>) -> CmdResult<Vec<Invitation>> {
    // The local profile never has any (nothing there syncs), so the UI can ask in either profile.
    state.with(|s| projects::invitations(s))
}

#[tauri::command]
pub async fn projects_join(state: State<'_, AppState>, project: String) -> CmdResult<()> {
    state.profiles.join_project(&project).await
}

#[tauri::command]
pub async fn projects_decline(state: State<'_, AppState>, project: String) -> CmdResult<()> {
    state.profiles.decline_project(&project).await
}
