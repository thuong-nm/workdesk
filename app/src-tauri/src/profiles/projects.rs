//! Projects (shared boards) as the app manages them (`docs/ipc.md` → Projects, `docs/sync-protocol.md` → Projects on
//! the client). Creating, renaming and choosing a project are local writes (`workdesk_core::projects`, see
//! `commands/projects.rs`). Membership — invite, cancel an invitation, remove a member, leave, delete a registered
//! project, join, decline — is a server call made here with the account's session: it needs the account profile and
//! the network (offline it fails with `offline` and changes nothing), and is followed by a sync cycle that brings the
//! result to this database. The UI hears of it, and of every other change of the projects or invitations a sync or
//! the MCP server writes, through `workdesk://projects-changed` ([`Profiles::notice_outside_change`]).

use std::sync::Arc;

use serde::Serialize;
use workdesk_core::account::{ApiClient, ApiError, User};
use workdesk_core::projects::{self, Invitation, Invite, Member, Project};
use workdesk_core::sync::Role;
use workdesk_core::text::name_key;
use workdesk_core::Store;

use super::{needs_account, AppEvent, Profiles};
use crate::error::{CmdError, CmdResult};

/// What `projects_invite` answers: the invitation, and whether an email with a link to the project went out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SentInvite {
    #[serde(flatten)]
    pub invite: Invite,
    pub emailed: bool,
}

/// A role an owner gives: `manager` (the default) or `developer`.
fn given_role(role: Option<&str>) -> CmdResult<Role> {
    match role.map(|r| r.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("manager") => Ok(Role::Manager),
        Some("developer") => Ok(Role::Developer),
        Some(other) => Err(invalid(format!(
            "\"{other}\" is not a role a member can have. Use \"manager\" (every task and the board) or \"developer\" \
             (only the tasks assigned to them)."
        ))),
    }
}

/// Payload of `workdesk://projects-changed`: every board of the database (as `projects_list` returns them) and the
/// invitations to this account (as `projects_invitations` returns them).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsState {
    pub projects: Vec<Project>,
    pub invitations: Vec<Invitation>,
}

impl ProjectsState {
    /// Reads them from `store` (`None`, logged, when they can't be read).
    pub(super) fn read(store: &Store) -> Option<ProjectsState> {
        match (projects::list_projects(store), projects::invitations(store)) {
            (Ok(projects), Ok(invitations)) => Some(ProjectsState {
                projects,
                invitations,
            }),
            (Err(e), _) | (_, Err(e)) => {
                tracing::warn!("can't read the projects: {e}");
                None
            }
        }
    }
}

/// A project call's error under the codes of `docs/ipc.md` → Projects: the server's sentence is kept.
fn project_error(e: ApiError) -> CmdError {
    let code = match &e {
        ApiError::NoSuchProject(_) => "not_found",
        ApiError::Forbidden(_) => "not_owner",
        ApiError::Validation { .. } | ApiError::Conflict(_) => "invalid",
        other => other.category(),
    };
    CmdError::new(code, e.to_string())
}

fn invalid(message: impl Into<String>) -> CmdError {
    CmdError::new("invalid", message)
}

/// A member as a person reads it: "Name (email)", or whichever of the two is known.
fn member_label(m: &Member) -> String {
    match (m.name.trim(), m.email.trim()) {
        ("", "") => m.user_id.clone(),
        (name, "") => name.to_string(),
        ("", email) => email.to_string(),
        (name, email) => format!("{name} ({email})"),
    }
}

/// The member of `p` named by `key`: a user id, an email address (case-insensitive) or a name (case-insensitive).
fn find_member<'a>(p: &'a Project, key: &str) -> CmdResult<&'a Member> {
    let key = key.trim();
    if let Some(m) = p.members.iter().find(|m| m.user_id == key) {
        return Ok(m);
    }
    let lower = key.to_lowercase();
    if let Some(m) = p
        .members
        .iter()
        .find(|m| m.email.trim().to_lowercase() == lower)
    {
        return Ok(m);
    }
    let k = name_key(key);
    let named: Vec<&Member> = p
        .members
        .iter()
        .filter(|m| name_key(&m.name) == k)
        .collect();
    match named.as_slice() {
        [one] => Ok(one),
        [] => Err(CmdError::new(
            "not_found",
            format!(
                "\"{key}\" is not a member of \"{}\". Members: {}.",
                p.name,
                p.members
                    .iter()
                    .map(member_label)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
        many => Err(CmdError::new(
            "ambiguous",
            format!(
                "\"{key}\" matches {} members of \"{}\": {}. Use the email address instead.",
                many.len(),
                p.name,
                many.iter()
                    .map(|m| member_label(m))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        )),
    }
}

/// The project an invitation to this account names: by project id, else by its name (case-insensitive) among the
/// invitations; anything else is taken as a project id, and the server decides.
fn invited_project(invitations: &[Invitation], key: &str) -> String {
    let key = key.trim();
    if let Some(i) = invitations.iter().find(|i| i.project_id == key) {
        return i.project_id.clone();
    }
    let k = name_key(key);
    let named: Vec<&Invitation> = invitations
        .iter()
        .filter(|i| name_key(&i.project_name) == k)
        .collect();
    match named.as_slice() {
        [one] => one.project_id.clone(),
        _ => key.to_string(),
    }
}

/// `p` must be a shared project, not the personal board.
fn not_personal(p: &Project) -> CmdResult<()> {
    if p.personal {
        return Err(invalid(
            "The personal board is private and can't be shared. Create a project to work with other people.",
        ));
    }
    Ok(())
}

impl Profiles {
    /// The name task updates written in the app are signed with: the signed-in account's (as the server last
    /// described it, in this run or — offline, after a restart — as the sync engine stored it); `""` in the local
    /// profile.
    pub async fn author_name(&self) -> String {
        let inner = self.inner.lock().await;
        let Some(id) = inner.profile.active_account() else {
            return String::new();
        };
        let mine = |u: &User| u.id.eq_ignore_ascii_case(&id);
        inner
            .client
            .as_ref()
            .and_then(|c| c.user())
            .filter(|u| mine(u))
            .or_else(|| inner.user.clone().filter(|u| mine(u)))
            .or_else(|| {
                self.db
                    .with(|s| projects::signed_in_user(s))
                    .ok()
                    .flatten()
                    .filter(|u| mine(u))
            })
            .map(|u| u.name.trim().to_string())
            .unwrap_or_default()
    }

    /// Called when another connection (the sync engine, the MCP server) wrote to the database: sends
    /// `workdesk://projects-changed` when the projects or the invitations are not what this connection last read.
    pub fn notice_outside_change(&self) {
        if let Some(state) = self.db.projects_changed() {
            (self.emit)(AppEvent::ProjectsChanged(state));
        }
    }

    /// A board of the account database by id or name; with `owner_action`, only when this account owns it (else
    /// `not_owner`, naming the owner).
    fn local_project(&self, project: &str, owner_action: Option<&str>) -> CmdResult<Project> {
        self.db.with_account(|s| match owner_action {
            Some(action) => projects::require_owner(s, project, action),
            None => projects::resolve_project(s, project),
        })
    }

    /// The server doesn't know `p` yet (created here, not registered): it will at the next sync, asked for now.
    async fn not_registered_yet(&self, p: &Project) -> CmdError {
        self.sync_now().await;
        invalid(format!(
            "\"{}\" isn't on the sync server yet: it is added there at the next sync, in a few seconds. Try again \
             then.",
            p.name
        ))
    }

    /// The account's session for a project call: the account profile with a sign-in that belongs to it (a sign-in
    /// found at startup is checked the way the sync engine checks it). Errors: `needs_account`, `auth`, `offline`.
    async fn project_client(&self) -> CmdResult<Arc<ApiClient>> {
        let (client, workspace) = {
            let inner = self.inner.lock().await;
            if inner.profile.active_account().is_none() {
                return Err(needs_account());
            }
            let workspace = self
                .db
                .with_account(|s| s.account_workspace_id())?
                .unwrap_or_default();
            let client = inner
                .client
                .clone()
                .filter(|c| c.is_signed_in())
                .ok_or_else(|| {
                    CmdError::new(
                        "auth",
                        "Sign in again to manage projects: the sign-in has ended.",
                    )
                })?;
            (client, workspace)
        };
        let user = match client.user() {
            Some(u) => u,
            None => client.me().await.map_err(project_error)?,
        };
        if user.workspace_id.trim() != workspace.trim() {
            return Err(CmdError::new(
                "auth",
                "The sign-in on this computer belongs to another account than the one shown. Sign out, then sign \
                 in again.",
            ));
        }
        Ok(client)
    }

    /// `projects_delete`: deletes a project this account owns. One the server doesn't know yet is deleted here at
    /// once (no network needed); a registered one is deleted on the server, for every member, and the sync that
    /// follows removes it here.
    pub async fn delete_project(&self, project: &str) -> CmdResult<()> {
        let p = self.local_project(project, Some("delete it"))?;
        not_personal(&p)?;
        if !p.registered {
            return self
                .db
                .with_account(|s| projects::delete_unregistered_project(s, &p.id));
        }
        let client = self.project_client().await?;
        client.delete_project(&p.id).await.map_err(project_error)?;
        tracing::info!(project = %p.id, "deleted a project");
        self.sync_now().await;
        Ok(())
    }

    /// `projects_invite`: invites an email address to a project this account owns, as a manager (the default) or a
    /// developer. A server set up for email sends the address a link to the project, in `locale` (the app's
    /// language); the answer says whether one went out.
    pub async fn invite(
        &self,
        project: &str,
        email: &str,
        role: Option<&str>,
        locale: Option<&str>,
    ) -> CmdResult<SentInvite> {
        let role = given_role(role)?;
        let email = email.trim();
        if email.is_empty() {
            return Err(invalid(
                "Give the email address of the person to invite: the one of their Google account.",
            ));
        }
        let p = self.local_project(project, Some("invite people"))?;
        not_personal(&p)?;
        if !p.registered {
            return Err(self.not_registered_yet(&p).await);
        }
        let client = self.project_client().await?;
        let sent = client
            .invite(&p.id, email, role, locale)
            .await
            .map_err(project_error)?;
        self.sync_now().await;
        Ok(SentInvite {
            invite: Invite::from(sent.invite),
            emailed: sent.emailed,
        })
    }

    /// `projects_set_member_role`: makes a member (by user id, email or name) of a project this account owns a
    /// manager or a developer. The sync that follows brings the new role here.
    pub async fn set_member_role(&self, project: &str, member: &str, role: &str) -> CmdResult<()> {
        let role = given_role(Some(role))?;
        let p = self.local_project(project, Some("change roles"))?;
        not_personal(&p)?;
        let m = find_member(&p, member)?;
        if m.role == Role::Owner || m.user_id == p.owner_id {
            return Err(invalid(format!(
                "{} owns \"{}\": the owner's role can't change.",
                member_label(m),
                p.name
            )));
        }
        if !p.registered {
            return Err(self.not_registered_yet(&p).await);
        }
        let user_id = m.user_id.clone();
        let client = self.project_client().await?;
        client
            .set_member_role(&p.id, &user_id, role)
            .await
            .map_err(project_error)?;
        tracing::info!(project = %p.id, role = role.as_str(), "changed a member's role");
        self.sync_now().await;
        Ok(())
    }

    /// `projects_cancel_invite`: cancels a pending invitation of a project this account owns (also when there is
    /// none).
    pub async fn cancel_invite(&self, project: &str, email: &str) -> CmdResult<()> {
        let email = email.trim();
        if email.is_empty() {
            return Err(invalid("Give the invited email address."));
        }
        let p = self.local_project(project, Some("cancel invitations"))?;
        not_personal(&p)?;
        if !p.registered {
            return Err(self.not_registered_yet(&p).await);
        }
        let client = self.project_client().await?;
        client
            .cancel_invite(&p.id, email)
            .await
            .map_err(project_error)?;
        self.sync_now().await;
        Ok(())
    }

    /// `projects_remove_member`: removes a member (by user id, email or name) from a project this account owns.
    pub async fn remove_member(&self, project: &str, member: &str) -> CmdResult<()> {
        let p = self.local_project(project, Some("remove members"))?;
        not_personal(&p)?;
        let m = find_member(&p, member)?;
        if m.role == Role::Owner || m.user_id == p.owner_id {
            return Err(invalid(format!(
                "{} owns \"{}\" and can't be removed. To stop sharing it, delete the project.",
                member_label(m),
                p.name
            )));
        }
        if !p.registered {
            return Err(self.not_registered_yet(&p).await);
        }
        let user_id = m.user_id.clone();
        let client = self.project_client().await?;
        client
            .remove_member(&p.id, &user_id)
            .await
            .map_err(project_error)?;
        self.sync_now().await;
        Ok(())
    }

    /// `projects_leave`: leaves a project this account is a manager or a developer of. The sync that follows removes it here, with
    /// any of its changes not synced yet.
    pub async fn leave_project(&self, project: &str) -> CmdResult<()> {
        let p = self.local_project(project, None)?;
        if p.personal {
            return Err(invalid("The personal board is yours: it can't be left."));
        }
        if p.role == Role::Owner {
            return Err(invalid(format!(
                "You own \"{}\", so you can't leave it. Delete it instead: that removes it for every member.",
                p.name
            )));
        }
        let client = self.project_client().await?;
        client.leave_project(&p.id).await.map_err(project_error)?;
        tracing::info!(project = %p.id, "left a project");
        self.sync_now().await;
        Ok(())
    }

    /// `projects_join`: accepts an invitation to this account (the project by id, or by its name among the
    /// invitations). The sync that follows brings the project's board here.
    pub async fn join_project(&self, project: &str) -> CmdResult<()> {
        let id = self.invitation(project)?;
        let client = self.project_client().await?;
        client.join_project(&id).await.map_err(project_error)?;
        tracing::info!(project = %id, "joined a project");
        self.sync_now().await;
        Ok(())
    }

    /// `projects_decline`: declines an invitation to this account (also when there is none).
    pub async fn decline_project(&self, project: &str) -> CmdResult<()> {
        let id = self.invitation(project)?;
        let client = self.project_client().await?;
        client.decline_project(&id).await.map_err(project_error)?;
        self.sync_now().await;
        Ok(())
    }

    /// The project id an invitation reference names (see [`invited_project`]).
    fn invitation(&self, project: &str) -> CmdResult<String> {
        if project.trim().is_empty() {
            return Err(invalid(
                "Say which invitation: the project's id (or name) from projects_invitations.",
            ));
        }
        let invitations = self.db.with_account(|s| projects::invitations(s))?;
        Ok(invited_project(&invitations, project))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(user_id: &str, name: &str, email: &str, role: Role) -> Member {
        Member {
            user_id: user_id.into(),
            name: name.into(),
            email: email.into(),
            role,
            joined_at: 1,
            person_id: String::new(),
        }
    }

    fn project() -> Project {
        Project {
            id: "p1".into(),
            name: "Website".into(),
            code: "WEB".into(),
            icon: String::new(),
            personal: false,
            role: Role::Owner,
            person_id: String::new(),
            owner_id: "u-ada".into(),
            members: vec![
                member("u-ada", "Ada", "ada@example.com", Role::Owner),
                member("u-bo", "Bo", "Bo@Example.com", Role::Manager),
                member("u-bo2", "Bo", "bo2@example.com", Role::Manager),
            ],
            invites: vec![],
            registered: true,
            current: false,
        }
    }

    #[test]
    fn members_are_found_by_id_email_or_name() {
        let p = project();
        assert_eq!(find_member(&p, "u-bo").unwrap().user_id, "u-bo");
        assert_eq!(find_member(&p, " bo@example.COM ").unwrap().user_id, "u-bo");
        assert_eq!(find_member(&p, "ada").unwrap().user_id, "u-ada");
        let e = find_member(&p, "bo").unwrap_err();
        assert_eq!(e.code, "ambiguous");
        assert!(e.message.contains("bo2@example.com"), "{}", e.message);
        let e = find_member(&p, "Chi").unwrap_err();
        assert_eq!(e.code, "not_found");
        assert!(
            e.message
                .contains("Members: Ada (ada@example.com), Bo (Bo@Example.com)"),
            "{}",
            e.message
        );
    }

    #[test]
    fn invitations_are_found_by_id_or_name() {
        let invitations = vec![Invitation {
            project_id: "p1".into(),
            project_name: "Website".into(),
            invited_by_name: "Ada".into(),
            invited_by_email: "ada@example.com".into(),
            invited_at: 1,
            role: Role::Manager,
        }];
        assert_eq!(invited_project(&invitations, "p1"), "p1");
        assert_eq!(invited_project(&invitations, " website "), "p1");
        assert_eq!(invited_project(&invitations, "p2"), "p2");
    }

    #[test]
    fn server_refusals_keep_their_sentence_under_the_ipc_codes() {
        for (e, code) in [
            (ApiError::NoSuchProject("gone".into()), "not_found"),
            (ApiError::Forbidden("owner only".into()), "not_owner"),
            (ApiError::Conflict("already a member".into()), "invalid"),
            (
                ApiError::Validation {
                    message: "bad address".into(),
                    fields: Default::default(),
                },
                "invalid",
            ),
            (ApiError::Offline("refused".into()), "offline"),
            (ApiError::InvalidToken, "auth"),
            (ApiError::RateLimited { retry_after: None }, "server"),
        ] {
            let message = e.to_string();
            assert_eq!(project_error(e), CmdError::new(code, message));
        }
    }
}
