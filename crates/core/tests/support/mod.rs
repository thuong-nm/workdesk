//! Shared by the sync integration tests: an in-memory sync server that follows the push / pull / projects rules of
//! `docs/sync-protocol.md` (protocol 3: per-field merge, projects), and "devices" (an account database, the app's
//! connection and a sync engine).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::types::Value as SqlValue;
use rusqlite::Connection;
use workdesk_core::account::User;
use workdesk_core::sync::{
    covers, fields, merge_records, BoxFuture, Hlc, InvitedBy, NotificationPage, ProjectList,
    PullResponse, PushAccepted, PushMerged, PushRefused, PushRejected, PushRequest, PushResponse,
    Role, ServerInvitation, ServerInvite, ServerMember, ServerNotification, ServerProject,
    SyncEngine, SyncRecord, SyncTransport, TransportError, SYNCED_TABLES,
};
use workdesk_core::Store;

/// A project as the server keeps it.
#[derive(Debug, Clone)]
pub struct ProjectState {
    pub id: String,
    pub name: String,
    pub owner_id: String,
    /// `(user id, role, joined_at)`, the owner first.
    pub members: Vec<(String, Role, i64)>,
    /// `(email, invited_at)`.
    pub invites: Vec<(String, i64)>,
    pub created_at: i64,
}

/// What the fake server holds and how it misbehaves.
#[derive(Debug, Default)]
pub struct ServerState {
    /// Latest version of every record, by (workspace, entity, id).
    pub records: BTreeMap<(String, String, String), SyncRecord>,
    pub seq: i64,
    /// Every account, by user id.
    pub accounts: BTreeMap<String, User>,
    /// Every project, by id.
    pub projects: BTreeMap<String, ProjectState>,
    /// Largest pull page the server returns (the protocol allows 500).
    pub page_limit: Option<usize>,
    /// Every call fails as if the server were unreachable.
    pub offline: bool,
    /// Every call fails with `SignedOut`.
    pub signed_out: bool,
    /// Every call fails with this error.
    pub fail_with: Option<TransportError>,
    /// Every answer arrives after this long.
    pub delay: Duration,
    /// Pushes fail as if the server were unreachable (pulls work).
    pub push_offline: bool,
    /// `GET /v1/projects` and `POST /v1/projects` fail as if the server were unreachable.
    pub projects_offline: bool,
    /// The next N pushes are stored, but their answer is lost (the client sees a timeout).
    pub lose_push_responses: u32,
    /// The next N registrations (`POST /v1/projects`) are stored, but their answer is lost.
    pub lose_register_responses: u32,
    /// After this many more successful pulls, pulls fail (as if the connection dropped mid-sync).
    pub fail_pulls_after: Option<usize>,
    pub push_calls: usize,
    pub pull_calls: usize,
    /// `GET /v1/projects`, `POST /v1/projects` and `DELETE /v1/projects/{id}` calls.
    pub project_calls: usize,
    /// `POST /v1/projects` calls that reached the server.
    pub register_calls: usize,
    /// The id of every `DELETE /v1/projects/{id}` the transport sent.
    pub project_deletes: Vec<String>,
    /// The `since` of every pull.
    pub pull_log: Vec<i64>,
    /// The `workspace` of every pull (`None` = personal).
    pub pull_workspaces: Vec<Option<String>>,
    /// Sizes of the accepted push batches.
    pub push_batches: Vec<usize>,
    /// Bytes of the JSON body of every push request that reached validation.
    pub push_bytes: Vec<usize>,
    /// Every record pushed (as sent), in order.
    pub pushed: Vec<SyncRecord>,
    /// The notification feed (`GET /v1/notifications`), by user id, oldest first.
    pub notifications: BTreeMap<String, Vec<ServerNotification>>,
    /// Largest notification page the server returns (200 by default).
    pub notification_page: Option<usize>,
    /// The `after` of every notification fetch.
    pub notification_log: Vec<i64>,
}

/// The server refuses request bodies over 5 MiB (`413 payload_too_large`).
pub const MAX_REQUEST_BYTES: usize = 5 * 1024 * 1024;

/// The stamp the server gives a project's `workspaces` record at registration.
pub const SERVER_DEVICE: &str = "server";

/// One account's session on the in-memory sync server. Several accounts ([`FakeServer::other_account`]) share one
/// server state, so projects can be shared between them.
#[derive(Debug)]
pub struct FakeServer {
    /// The account's personal workspace.
    pub workspace_id: String,
    pub user: User,
    state: Arc<Mutex<ServerState>>,
}

fn validation(message: String) -> TransportError {
    TransportError::Server {
        status: 400,
        code: "validation".into(),
        message,
    }
}

fn not_found() -> TransportError {
    TransportError::Server {
        status: 404,
        code: "not_found".into(),
        message: "No such project.".into(),
    }
}

fn new_user(email: &str) -> User {
    User {
        id: uuid::Uuid::now_v7().to_string(),
        email: email.to_string(),
        name: email.split('@').next().unwrap_or("").to_string(),
        workspace_id: uuid::Uuid::now_v7().to_string(),
        created_at: 1,
        ..Default::default()
    }
}

/// Without the server's fields (to tell whether a stored version changed).
fn bare(r: &SyncRecord) -> SyncRecord {
    SyncRecord {
        server_seq: None,
        updated_at: None,
        ..r.clone()
    }
}

impl FakeServer {
    pub fn new() -> Arc<FakeServer> {
        let user = new_user("ada@example.com");
        let mut st = ServerState::default();
        st.accounts.insert(user.id.clone(), user.clone());
        Arc::new(FakeServer {
            workspace_id: user.workspace_id.clone(),
            user,
            state: Arc::new(Mutex::new(st)),
        })
    }

    /// Another account on the same server (its own personal workspace and session).
    pub fn other_account(&self, email: &str) -> Arc<FakeServer> {
        let user = new_user(email);
        self.state().accounts.insert(user.id.clone(), user.clone());
        Arc::new(FakeServer {
            workspace_id: user.workspace_id.clone(),
            user,
            state: self.state.clone(),
        })
    }

    pub fn state(&self) -> MutexGuard<'_, ServerState> {
        self.state.lock().unwrap()
    }

    pub fn transport(self: &Arc<Self>) -> Arc<dyn SyncTransport> {
        self.clone()
    }

    pub fn seq(&self) -> i64 {
        self.state().seq
    }

    /// Push and pull calls so far.
    pub fn calls(&self) -> usize {
        let st = self.state();
        st.push_calls + st.pull_calls
    }

    /// The record of `entity`/`id` in any workspace.
    pub fn record(&self, entity: &str, id: &str) -> Option<SyncRecord> {
        self.state()
            .records
            .iter()
            .find(|((_, e, i), _)| e == entity && i == id)
            .map(|(_, r)| r.clone())
    }

    /// Live (not purged, not soft-deleted) records of an entity in this account's personal workspace.
    pub fn live(&self, entity: &str) -> Vec<SyncRecord> {
        self.live_in(&self.workspace_id, entity)
    }

    /// Live records of an entity in a workspace.
    pub fn live_in(&self, workspace: &str, entity: &str) -> Vec<SyncRecord> {
        self.state()
            .records
            .values()
            .filter(|r| {
                r.workspace_id == workspace && r.entity == entity && r.data.is_some() && !r.deleted
            })
            .cloned()
            .collect()
    }

    /// Every record of a workspace (purges included).
    pub fn records_of(&self, workspace: &str) -> Vec<SyncRecord> {
        self.state()
            .records
            .values()
            .filter(|r| r.workspace_id == workspace)
            .cloned()
            .collect()
    }

    /// Stores a record as it is (complete `fields`), as if another device had pushed it and won everything.
    pub fn inject(&self, rec: SyncRecord) -> i64 {
        let mut st = self.state();
        st.seq += 1;
        let seq = st.seq;
        let stored = SyncRecord {
            server_seq: Some(seq),
            updated_at: Some(1),
            ..rec.with_complete_fields()
        };
        st.records.insert(
            (
                stored.workspace_id.clone(),
                stored.entity.clone(),
                stored.id.clone(),
            ),
            stored,
        );
        seq
    }

    /// Whether this account may read and write `workspace` now.
    fn may_access(&self, st: &ServerState, workspace: &str) -> bool {
        workspace == self.workspace_id
            || st
                .projects
                .get(workspace)
                .is_some_and(|p| p.members.iter().any(|(u, _, _)| *u == self.user.id))
    }

    fn role_in(&self, st: &ServerState, project: &str) -> Option<Role> {
        st.projects.get(project).and_then(|p| {
            p.members
                .iter()
                .find(|(u, _, _)| *u == self.user.id)
                .map(|(_, r, _)| *r)
        })
    }

    fn validate(&self, records: &[SyncRecord]) -> Result<(), TransportError> {
        // The body exactly as the client sends it.
        let bytes = serde_json::to_vec(&PushRequest {
            records: records.to_vec(),
        })
        .unwrap()
        .len();
        self.state().push_bytes.push(bytes);
        if bytes > MAX_REQUEST_BYTES {
            return Err(TransportError::Server {
                status: 413,
                code: "payload_too_large".into(),
                message: "The request is too large.".into(),
            });
        }
        if records.len() > 500 {
            return Err(validation("A push holds at most 500 records.".into()));
        }
        let st = self.state();
        for (i, r) in records.iter().enumerate() {
            if !SYNCED_TABLES.contains(&r.entity.as_str()) {
                return Err(validation(format!("records[{i}].entity is unknown.")));
            }
            if r.entity == "workspaces" && r.id != r.workspace_id {
                return Err(validation(format!(
                    "records[{i}].id must be its workspace id."
                )));
            }
            if ["notes", "drawings", "drawing_elements"].contains(&r.entity.as_str())
                && st.projects.contains_key(&r.workspace_id)
            {
                return Err(validation(format!(
                    "records[{i}].entity: {} belong to the personal workspace.",
                    r.entity
                )));
            }
            if !Hlc::is_valid(&r.hlc) {
                return Err(validation(format!("records[{i}].hlc is not a valid HLC.")));
            }
            if r.id.is_empty() || r.id.len() > 64 || r.device_id.len() > 64 {
                return Err(validation(format!("records[{i}] has a bad id.")));
            }
            if r.data.as_ref().is_some_and(|d| !d.is_object()) {
                return Err(validation(format!(
                    "records[{i}].data must be an object or null."
                )));
            }
            if r.server_seq.is_some() || r.updated_at.is_some() {
                return Err(validation(format!("records[{i}] carries server fields.")));
            }
            if let Some(f) = &r.fields {
                let own = r.stamp();
                for (k, s) in f {
                    let known = k == fields::DELETED
                        || r.data
                            .as_ref()
                            .and_then(|d| d.as_object())
                            .is_some_and(|d| d.contains_key(k));
                    if !known || !fields::is_valid_stamp(s) || s.as_str() > own.as_str() {
                        return Err(validation(format!("records[{i}].fields.{k} is not valid.")));
                    }
                }
            }
        }
        Ok(())
    }

    fn do_push(&self, records: &[SyncRecord]) -> Result<PushResponse, TransportError> {
        let mut st = self.state();
        st.push_calls += 1;
        if let Some(e) = st.fail_with.clone() {
            return Err(e);
        }
        if st.signed_out {
            return Err(TransportError::SignedOut);
        }
        if st.offline || st.push_offline {
            return Err(TransportError::Offline("connection refused".into()));
        }
        drop(st);
        self.validate(records)?;
        let mut st = self.state();
        st.pushed.extend(records.iter().cloned());
        let mut resp = PushResponse::default();
        for r in records {
            if !self.may_access(&st, &r.workspace_id) {
                resp.refused.push(PushRefused {
                    entity: r.entity.clone(),
                    id: r.id.clone(),
                    workspace_id: r.workspace_id.clone(),
                    reason: "not_member".into(),
                });
                continue;
            }
            let key = (r.workspace_id.clone(), r.entity.clone(), r.id.clone());
            let stored = st.records.get(&key).cloned();
            let project_ws = st.projects.contains_key(&r.workspace_id);
            if project_ws
                && r.entity == "workspaces"
                && (self.role_in(&st, &r.workspace_id) != Some(Role::Owner)
                    || r.deleted
                    || r.is_purge())
            {
                resp.rejected.push(PushRejected {
                    entity: r.entity.clone(),
                    id: r.id.clone(),
                    server_record: stored.expect("registration stores the workspaces record"),
                });
                continue;
            }
            let pushed = r.clone().with_complete_fields();
            let result = match &stored {
                None => pushed.clone(),
                // The server's rule: on equal stamps the stored version stands.
                Some(s) => merge_records(&pushed, &bare(s)),
            };
            let changed = stored.as_ref().is_none_or(|s| bare(s) != bare(&result));
            let seq = if changed {
                st.seq += 1;
                let seq = st.seq;
                if r.workspace_id != self.workspace_id && r.entity == "workspaces" {
                    if let Some(name) = result
                        .data
                        .as_ref()
                        .and_then(|d| d.get("name"))
                        .and_then(|n| n.as_str())
                    {
                        let name = name.to_string();
                        if let Some(p) = st.projects.get_mut(&r.workspace_id) {
                            p.name = name;
                        }
                    }
                }
                st.records.insert(
                    key,
                    SyncRecord {
                        server_seq: Some(seq),
                        updated_at: Some(seq),
                        ..result.clone()
                    },
                );
                seq
            } else {
                stored.as_ref().and_then(|s| s.server_seq).unwrap()
            };
            if covers(&result, &pushed) {
                resp.accepted.push(PushAccepted {
                    entity: r.entity.clone(),
                    id: r.id.clone(),
                    server_seq: seq,
                });
            } else {
                resp.merged.push(PushMerged {
                    entity: r.entity.clone(),
                    id: r.id.clone(),
                    server_record: SyncRecord {
                        server_seq: Some(seq),
                        updated_at: Some(seq),
                        ..result
                    },
                });
            }
        }
        st.push_batches.push(records.len());
        if st.lose_push_responses > 0 {
            st.lose_push_responses -= 1;
            return Err(TransportError::Offline("the request timed out".into()));
        }
        Ok(resp)
    }

    fn do_pull(
        &self,
        workspace: Option<&str>,
        since: i64,
        limit: usize,
    ) -> Result<PullResponse, TransportError> {
        let mut st = self.state();
        st.pull_calls += 1;
        st.pull_log.push(since);
        st.pull_workspaces.push(workspace.map(str::to_string));
        if let Some(e) = st.fail_with.clone() {
            return Err(e);
        }
        if st.signed_out {
            return Err(TransportError::SignedOut);
        }
        if st.offline {
            return Err(TransportError::Offline("connection refused".into()));
        }
        if let Some(n) = st.fail_pulls_after {
            if n == 0 {
                return Err(TransportError::Offline("connection reset".into()));
            }
            st.fail_pulls_after = Some(n - 1);
        }
        let ws = workspace.unwrap_or(&self.workspace_id).to_string();
        if !self.may_access(&st, &ws) {
            return Err(not_found());
        }
        let limit = limit.clamp(1, 500).min(st.page_limit.unwrap_or(500).max(1));
        let mut newer: Vec<&SyncRecord> = st
            .records
            .values()
            .filter(|r| r.workspace_id == ws && r.server_seq.unwrap() > since)
            .collect();
        newer.sort_by_key(|r| r.server_seq);
        let has_more = newer.len() > limit;
        let records: Vec<SyncRecord> = newer.into_iter().take(limit).cloned().collect();
        let next_seq = records.last().map_or(since, |r| r.server_seq.unwrap());
        Ok(PullResponse {
            records,
            next_seq,
            has_more,
        })
    }

    fn check_projects_call(&self) -> Result<(), TransportError> {
        let mut st = self.state();
        st.project_calls += 1;
        if let Some(e) = st.fail_with.clone() {
            return Err(e);
        }
        if st.signed_out {
            return Err(TransportError::SignedOut);
        }
        if st.offline || st.projects_offline {
            return Err(TransportError::Offline("connection refused".into()));
        }
        Ok(())
    }

    fn describe(&self, st: &ServerState, p: &ProjectState) -> ServerProject {
        let members = p
            .members
            .iter()
            .map(|(u, role, at)| {
                let user = st.accounts.get(u).cloned().unwrap_or_else(|| new_user("?"));
                ServerMember {
                    user_id: u.clone(),
                    name: user.name,
                    email: user.email,
                    role: *role,
                    joined_at: *at,
                }
            })
            .collect();
        ServerProject {
            id: p.id.clone(),
            name: p.name.clone(),
            role: self.role_in(st, &p.id).unwrap_or(Role::Manager),
            owner_id: p.owner_id.clone(),
            members,
            invites: p
                .invites
                .iter()
                .map(|(email, at)| ServerInvite {
                    email: email.clone(),
                    invited_at: *at,
                    role: Role::Manager,
                })
                .collect(),
            created_at: p.created_at,
        }
    }

    /// `GET /v1/projects` of this account.
    pub fn project_list(&self) -> ProjectList {
        let st = self.state();
        let mut projects: Vec<&ProjectState> = st
            .projects
            .values()
            .filter(|p| p.members.iter().any(|(u, _, _)| *u == self.user.id))
            .collect();
        projects.sort_by_key(|p| (p.created_at, p.id.clone()));
        let invitations = st
            .projects
            .values()
            .filter(|p| {
                !p.members.iter().any(|(u, _, _)| *u == self.user.id)
                    && p.invites.iter().any(|(e, _)| *e == self.user.email)
            })
            .map(|p| {
                let owner = st.accounts.get(&p.owner_id).cloned();
                ServerInvitation {
                    project_id: p.id.clone(),
                    project_name: p.name.clone(),
                    invited_by: InvitedBy {
                        name: owner.as_ref().map(|u| u.name.clone()).unwrap_or_default(),
                        email: owner.map(|u| u.email).unwrap_or_default(),
                    },
                    role: Role::Manager,
                    invited_at: p
                        .invites
                        .iter()
                        .find(|(e, _)| *e == self.user.email)
                        .map_or(0, |(_, at)| *at),
                }
            })
            .collect();
        ProjectList {
            projects: projects.iter().map(|p| self.describe(&st, p)).collect(),
            invitations,
        }
    }

    /// `POST /v1/projects {id, name}` as this account.
    pub fn register(&self, id: &str, name: &str) -> Result<ServerProject, TransportError> {
        let out = self.do_register(id, name);
        let mut st = self.state();
        st.register_calls += 1;
        if out.is_ok() && st.lose_register_responses > 0 {
            st.lose_register_responses -= 1;
            return Err(TransportError::Offline("the request timed out".into()));
        }
        out
    }

    fn do_register(&self, id: &str, name: &str) -> Result<ServerProject, TransportError> {
        let mut st = self.state();
        if let Some(p) = st.projects.get(id) {
            return if p.owner_id == self.user.id {
                let p = p.clone();
                Ok(self.describe(&st, &p))
            } else {
                Err(TransportError::Server {
                    status: 409,
                    code: "conflict".into(),
                    message: "That id is taken.".into(),
                })
            };
        }
        if st.accounts.values().any(|u| u.workspace_id == id) {
            return Err(TransportError::Server {
                status: 409,
                code: "conflict".into(),
                message: "That id is an account's workspace.".into(),
            });
        }
        st.seq += 1;
        let seq = st.seq;
        let p = ProjectState {
            id: id.to_string(),
            name: name.to_string(),
            owner_id: self.user.id.clone(),
            members: vec![(self.user.id.clone(), Role::Owner, seq)],
            invites: Vec::new(),
            created_at: seq,
        };
        st.projects.insert(id.to_string(), p.clone());
        let rec = SyncRecord {
            entity: "workspaces".into(),
            id: id.to_string(),
            workspace_id: id.to_string(),
            data: Some(serde_json::json!({"name": name, "created_at": seq, "updated_at": seq})),
            fields: None,
            version: 0,
            hlc: Hlc::ZERO.to_string(),
            deleted: false,
            device_id: SERVER_DEVICE.into(),
            server_seq: Some(seq),
            updated_at: Some(seq),
            hidden: false,
        }
        .with_complete_fields();
        st.records
            .insert((id.to_string(), "workspaces".into(), id.to_string()), rec);
        Ok(self.describe(&st, &p))
    }

    /// `POST /v1/projects/{id}/invites` as this account (the owner).
    pub fn invite(&self, project: &str, email: &str) {
        let mut st = self.state();
        let seq = st.seq;
        let p = st.projects.get_mut(project).expect("project");
        assert_eq!(p.owner_id, self.user.id, "only the owner invites");
        if !p.invites.iter().any(|(e, _)| e == email) {
            p.invites.push((email.to_string(), seq));
        }
    }

    /// `POST /v1/projects/{id}/join` as this account.
    pub fn join(&self, project: &str) {
        let mut st = self.state();
        let seq = st.seq;
        let email = self.user.email.clone();
        let p = st.projects.get_mut(project).expect("project");
        let before = p.invites.len();
        p.invites.retain(|(e, _)| *e != email);
        assert!(p.invites.len() < before, "no invitation for {email}");
        p.members.push((self.user.id.clone(), Role::Manager, seq));
    }

    /// `DELETE /v1/projects/{id}/members/{user}` (the owner removes an editor, or an editor leaves).
    pub fn remove_member(&self, project: &str, user_id: &str) {
        let mut st = self.state();
        let p = st.projects.get_mut(project).expect("project");
        p.members.retain(|(u, _, _)| u != user_id);
    }

    /// `DELETE /v1/projects/{id}` as the owner: the project and its records are gone for everyone.
    pub fn delete_project(&self, project: &str) {
        self.try_delete_project(project)
            .expect("the owner deletes the project");
    }

    /// `DELETE /v1/projects/{id}`: `404` for no such project, `403` when this account does not own it.
    pub fn try_delete_project(&self, project: &str) -> Result<(), TransportError> {
        let mut st = self.state();
        match st.projects.get(project) {
            None => return Err(not_found()),
            Some(p) if p.owner_id != self.user.id => {
                return Err(TransportError::Server {
                    status: 403,
                    code: "forbidden".into(),
                    message: "Only the owner can delete the project.".into(),
                })
            }
            Some(_) => {}
        }
        st.projects.remove(project);
        st.records.retain(|(ws, _, _), _| ws != project);
        Ok(())
    }
}

fn delayed<'a, T: Send + 'a>(delay: Duration, out: T) -> BoxFuture<'a, T> {
    Box::pin(async move {
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        out
    })
}

impl SyncTransport for FakeServer {
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
        let delay = self.state().delay;
        delayed(delay, self.do_push(records))
    }

    fn pull<'a>(
        &'a self,
        workspace: Option<&'a str>,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'a, Result<PullResponse, TransportError>> {
        let delay = self.state().delay;
        delayed(delay, self.do_pull(workspace, since, limit))
    }

    fn projects(&self) -> BoxFuture<'_, Result<ProjectList, TransportError>> {
        let delay = self.state().delay;
        let out = self.check_projects_call().map(|()| self.project_list());
        delayed(delay, out)
    }

    fn register_project<'a>(
        &'a self,
        id: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<ServerProject, TransportError>> {
        let delay = self.state().delay;
        let out = self
            .check_projects_call()
            .and_then(|()| self.register(id, name));
        delayed(delay, out)
    }

    fn delete_project<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), TransportError>> {
        let delay = self.state().delay;
        let out = self.check_projects_call().and_then(|()| {
            self.state().project_deletes.push(id.to_string());
            self.try_delete_project(id)
        });
        delayed(delay, out)
    }

    fn notifications(&self, after: i64) -> BoxFuture<'_, Result<NotificationPage, TransportError>> {
        let delay = self.state().delay;
        let checked = {
            let st = self.state();
            match (&st.fail_with, st.signed_out, st.offline) {
                (Some(e), _, _) => Err(e.clone()),
                (None, true, _) => Err(TransportError::SignedOut),
                (None, false, true) => Err(TransportError::Offline("connection refused".into())),
                (None, false, false) => Ok(()),
            }
        };
        let out = checked.map(|()| {
            let mut st = self.state();
            st.notification_log.push(after);
            let limit = st.notification_page.unwrap_or(200);
            let mut events: Vec<ServerNotification> = st
                .notifications
                .get(&self.user.id)
                .into_iter()
                .flatten()
                .filter(|n| n.seq > after)
                .cloned()
                .collect();
            let has_more = events.len() > limit;
            events.truncate(limit);
            NotificationPage {
                notifications: events,
                has_more,
            }
        });
        delayed(delay, out)
    }

    fn user(&self) -> Option<User> {
        Some(self.user.clone())
    }
}

impl FakeServer {
    /// Records a `task_assigned` event for this account (the server's `seq` moves on); returns its `seq`.
    pub fn notify_assigned(
        &self,
        project_id: &str,
        task_id: &str,
        title: &str,
        actor: &str,
    ) -> i64 {
        let mut st = self.state();
        st.seq += 1;
        let seq = st.seq;
        st.notifications
            .entry(self.user.id.clone())
            .or_default()
            .push(ServerNotification {
                seq,
                kind: "task_assigned".into(),
                project_id: project_id.into(),
                project_name: "Project".into(),
                task_id: task_id.into(),
                task_title: title.into(),
                role: String::new(),
                actor_name: actor.into(),
                created_at: workdesk_core::now_ms(),
            });
        seq
    }
}

/// One signed-in device: its account database, the app's connection and a sync engine (its own connection).
pub struct Device {
    pub dir: tempfile::TempDir,
    pub path: PathBuf,
    pub app: Store,
    pub engine: SyncEngine,
}

pub fn device(server: &Arc<FakeServer>) -> Device {
    device_with(server, 500)
}

pub fn device_with(server: &Arc<FakeServer>, page_size: usize) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts").join("user").join("workdesk.db");
    let app = Store::open_account(&path, &server.workspace_id).unwrap();
    let engine = SyncEngine::new(&path, &server.workspace_id, server.transport())
        .unwrap()
        .with_local_db(dir.path().join("workdesk.db"))
        .with_page_size(page_size);
    Device {
        dir,
        path,
        app,
        engine,
    }
}

impl Device {
    pub fn peek(&self) -> Connection {
        Connection::open(&self.path).unwrap()
    }

    /// Every row of a table (all columns, sync columns included), ordered by id.
    pub fn rows(&self, table: &str) -> Vec<Vec<SqlValue>> {
        rows(&self.peek(), table)
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.peek().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    pub fn inbox(&self) -> i64 {
        self.count("SELECT count(*) FROM sync_inbox")
    }

    pub fn state(&self, key: &str) -> Option<String> {
        use rusqlite::OptionalExtension;
        self.peek()
            .query_row("SELECT value FROM sync_state WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .unwrap()
    }

    pub async fn sync(&self) -> workdesk_core::sync::SyncReport {
        self.engine.sync_once().await.unwrap()
    }
}

pub fn rows(conn: &Connection, table: &str) -> Vec<Vec<SqlValue>> {
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2"))
        .unwrap();
    let n = stmt.column_count();
    let rows = stmt
        .query_map([], |r| {
            (0..n)
                .map(|i| r.get::<_, SqlValue>(i))
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap();
    rows.collect::<rusqlite::Result<_>>().unwrap()
}

/// Asserts that two devices hold exactly the same synced data (every column of every synced table, sync
/// columns included, and the assignees).
pub fn assert_same_data(a: &Device, b: &Device) {
    for table in SYNCED_TABLES.iter().chain(["board_task_assignees"].iter()) {
        assert_eq!(a.rows(table), b.rows(table), "{table} differs");
    }
}

/// Waits (up to `timeout`) until `f` is true.
pub async fn wait_until(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let end = tokio::time::Instant::now() + timeout;
    loop {
        if f() {
            return true;
        }
        if tokio::time::Instant::now() >= end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub fn local_db(dir: &Path) -> PathBuf {
    dir.join("workdesk.db")
}
