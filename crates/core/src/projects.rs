//! Projects: shared boards (`docs/sync-protocol.md` → Projects, Projects on the client).
//!
//! Every database has its **personal** workspace ([`Store::workspace_id`]): the local profile's only one, an
//! account's private board and the only home of notes. An account database may also hold **projects**: other
//! workspaces (a `workspaces` row plus a row in the local-only `projects` table), each its own board that its owner
//! shares with other accounts. Board functions take a project reference ([`crate::board`]): an id or a
//! case-insensitive name (the personal workspace included, e.g. "Personal"), or `None` for the **current** project
//! (`app_settings` [`CURRENT_PROJECT_SETTING`], falling back to the personal workspace).
//!
//! Membership itself (invite, join, leave, remove, delete) is made of server calls
//! ([`crate::account::ApiClient`]); the sync engine's refresh brings the result here (see [`apply_project_list`]).

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::sync::{
    state, ProjectList, Role, ServerInvitation, ServerInvite, ServerMember, ServerProject,
};
use crate::text::{collapse_spaces, name_key};
use crate::{now_ms, Error, Result, Store};

/// `app_settings` key of the project the app shows (a workspace id). Missing or unknown = the personal workspace.
pub const CURRENT_PROJECT_SETTING: &str = "board.project";

/// `sync_state` key: the last list of invitations to this account (JSON, wire field names).
pub(crate) const INVITATIONS: &str = "invitations";

/// `sync_state` key: the signed-in account as the server last described it (JSON [`crate::account::User`]); the
/// owner of a project created offline.
pub(crate) const ACCOUNT_USER: &str = "account_user";
/// `sync_state` key: ids of projects deleted here while unregistered (a JSON array). The server may have them all the
/// same (a registration whose answer was lost, or one that raced the deletion): no refresh or registration brings them
/// back here, and the engine deletes them on the server. An id is forgotten once the server answers that it has no
/// such project (a refresh that does not list it, or the `DELETE`).
pub(crate) const DELETED_PROJECTS: &str = "deleted_projects";

/// The longest project name (characters, after trimming).
pub const MAX_PROJECT_NAME: usize = 100;

/// A board this database holds: the personal workspace or a project.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// The workspace id.
    pub id: String,
    pub name: String,
    /// The personal workspace (private; holds the notes; can't be shared, renamed or deleted).
    pub personal: bool,
    /// This account's role (`owner` for the personal workspace).
    pub role: Role,
    /// The owner's user id (`""` while unknown: the personal workspace before the first sync, a project created
    /// offline before its registration).
    pub owner_id: String,
    /// The owner first, then by joining time (empty for the personal workspace).
    pub members: Vec<Member>,
    /// Pending invitations, oldest first.
    pub invites: Vec<Invite>,
    /// The server knows it: a project registered (or listed) by the server; the personal workspace of an account
    /// database. `false` for a project created offline and not registered yet, and in the local profile.
    pub registered: bool,
    /// The project the app shows ([`current_project`]).
    pub current: bool,
}

/// A member of a project.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user_id: String,
    pub name: String,
    pub email: String,
    pub role: Role,
    pub joined_at: i64,
}

/// A pending invitation of a project.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub email: String,
    pub invited_at: i64,
}

/// An invitation addressed to this account (from the last refresh, so the app shows it offline).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub project_id: String,
    pub project_name: String,
    pub invited_by_name: String,
    pub invited_by_email: String,
    pub invited_at: i64,
}

impl From<ServerMember> for Member {
    fn from(m: ServerMember) -> Self {
        Member {
            user_id: m.user_id,
            name: m.name,
            email: m.email,
            role: m.role,
            joined_at: m.joined_at,
        }
    }
}

impl From<ServerInvite> for Invite {
    fn from(i: ServerInvite) -> Self {
        Invite {
            email: i.email,
            invited_at: i.invited_at,
        }
    }
}

impl From<ServerInvitation> for Invitation {
    fn from(i: ServerInvitation) -> Self {
        Invitation {
            project_id: i.project_id,
            project_name: i.project_name,
            invited_by_name: i.invited_by.name,
            invited_by_email: i.invited_by.email,
            invited_at: i.invited_at,
        }
    }
}

// ------------------------------------------------------------------------------------------------ reading

/// One row of `projects` with its workspace's name.
struct Row {
    id: String,
    name: String,
    role: String,
    owner_id: String,
    members: String,
    invites: String,
    registered: bool,
}

fn rows(conn: &Connection) -> Result<Vec<Row>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.workspace_id, coalesce(w.name, ''), p.role, p.owner_id, p.members, p.invites, p.registered
         FROM projects p LEFT JOIN workspaces w ON w.id = p.workspace_id
         ORDER BY coalesce(w.created_at, 0), p.workspace_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Row {
            id: r.get(0)?,
            name: r.get(1)?,
            role: r.get(2)?,
            owner_id: r.get(3)?,
            members: r.get(4)?,
            invites: r.get(5)?,
            registered: r.get::<_, i64>(6)? != 0,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn parse_list<T: serde::de::DeserializeOwned>(json: &str) -> Vec<T> {
    serde_json::from_str(json).unwrap_or_default()
}

/// The signed-in account as last seen by the sync engine.
pub(crate) fn account_user(conn: &Connection) -> Result<Option<crate::account::User>> {
    Ok(state::get(conn, ACCOUNT_USER)?.and_then(|j| serde_json::from_str(&j).ok()))
}

fn workspace_name(conn: &Connection, id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT name FROM workspaces WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?)
}

/// `(id, name)` of every board of the database: the personal workspace first, then the projects (oldest first).
fn boards(conn: &Connection, personal: &str) -> Result<Vec<(String, String)>> {
    let mut out = vec![(
        personal.to_string(),
        workspace_name(conn, personal)?.unwrap_or_else(|| "Personal".into()),
    )];
    out.extend(rows(conn)?.into_iter().map(|r| (r.id, r.name)));
    Ok(out)
}

/// The ids of the projects this database holds (the personal workspace not included).
pub(crate) fn held_projects(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare_cached("SELECT workspace_id FROM projects ORDER BY workspace_id")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// `(id, pull cursor)` of the registered projects (the ones pushed and pulled).
pub(crate) fn registered_projects(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT workspace_id, last_pulled_seq FROM projects WHERE registered = 1 ORDER BY workspace_id",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// `(id, name)` of the projects created here and not registered yet.
pub(crate) fn unregistered_projects(conn: &Connection) -> Result<Vec<(String, String)>> {
    Ok(rows(conn)?
        .into_iter()
        .filter(|r| !r.registered)
        .map(|r| (r.id, r.name))
        .collect())
}

/// The workspaces whose rows are pushed: the personal one and every registered project.
pub(crate) fn pushable_workspaces(conn: &Connection, personal: &str) -> Result<HashSet<String>> {
    let mut out: HashSet<String> = registered_projects(conn)?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    out.insert(personal.to_string());
    Ok(out)
}

/// Whether some project of this database has another member besides this account (the scheduler then syncs more
/// often, so a teammate's change shows up soon).
pub fn has_shared_project(store: &Store) -> Result<bool> {
    has_shared_project_on(store.conn())
}

pub(crate) fn has_shared_project_on(conn: &Connection) -> Result<bool> {
    Ok(rows(conn)?
        .iter()
        .any(|r| parse_list::<serde_json::Value>(&r.members).len() > 1))
}

/// The current project's id: the [`CURRENT_PROJECT_SETTING`] when it names a board of this database, else the
/// personal workspace.
fn current_id(conn: &Connection, personal: &str) -> Result<String> {
    let chosen: Option<String> = conn
        .prepare_cached("SELECT value FROM app_settings WHERE key = ?1")?
        .query_row([CURRENT_PROJECT_SETTING], |r| r.get(0))
        .optional()?;
    if let Some(id) = chosen.map(|s| s.trim().to_string()) {
        if id == personal || held_projects(conn)?.contains(&id) {
            return Ok(id);
        }
    }
    Ok(personal.to_string())
}

fn all(conn: &Connection, personal: &str) -> Result<Vec<Project>> {
    let account = state::get(conn, state::ACCOUNT_WORKSPACE_ID)?.is_some();
    let current = current_id(conn, personal)?;
    let mut out = vec![Project {
        id: personal.to_string(),
        name: workspace_name(conn, personal)?.unwrap_or_else(|| "Personal".into()),
        personal: true,
        role: Role::Owner,
        owner_id: account_user(conn)?.map(|u| u.id).unwrap_or_default(),
        members: Vec::new(),
        invites: Vec::new(),
        registered: account,
        current: current == personal,
    }];
    for r in rows(conn)? {
        out.push(Project {
            current: current == r.id,
            id: r.id,
            name: r.name,
            personal: false,
            role: Role::parse(&r.role),
            owner_id: r.owner_id,
            members: parse_list::<ServerMember>(&r.members)
                .into_iter()
                .map(Member::from)
                .collect(),
            invites: parse_list::<ServerInvite>(&r.invites)
                .into_iter()
                .map(Invite::from)
                .collect(),
            registered: r.registered,
        });
    }
    Ok(out)
}

/// Finds a board by id or case-insensitive name.
fn find(conn: &Connection, personal: &str, key: &str) -> Result<Project> {
    let all = all(conn, personal)?;
    let key = key.trim();
    if let Some(p) = all.iter().find(|p| p.id == key) {
        return Ok(p.clone());
    }
    let k = name_key(key);
    let matches: Vec<&Project> = all.iter().filter(|p| name_key(&p.name) == k).collect();
    match matches.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(Error::not_found(
            "project",
            key,
            all.iter().map(|p| p.name.clone()).collect(),
        )),
        many => Err(Error::Ambiguous {
            kind: "project",
            query: key.to_string(),
            candidates: many
                .iter()
                .map(|p| format!("\"{}\" ({})", p.name, p.id))
                .collect(),
        }),
    }
}

/// The workspace a board call works on: `project` (id or case-insensitive name; `None` or blank = the current
/// project).
pub(crate) fn scope(conn: &Connection, personal: &str, project: Option<&str>) -> Result<String> {
    match project.map(str::trim).filter(|p| !p.is_empty()) {
        None => current_id(conn, personal),
        Some(key) => {
            // The common cases without loading every member list.
            if key == personal || held_projects(conn)?.iter().any(|id| id == key) {
                return Ok(key.to_string());
            }
            let all = boards(conn, personal)?;
            let k = name_key(key);
            let matches: Vec<&(String, String)> =
                all.iter().filter(|(_, name)| name_key(name) == k).collect();
            match matches.as_slice() {
                [(id, _)] => Ok(id.clone()),
                [] => Err(Error::not_found(
                    "project",
                    key,
                    all.iter().map(|(_, name)| name.clone()).collect(),
                )),
                many => Err(Error::Ambiguous {
                    kind: "project",
                    query: key.to_string(),
                    candidates: many
                        .iter()
                        .map(|(id, name)| format!("\"{name}\" ({id})"))
                        .collect(),
                }),
            }
        }
    }
}

/// The name of the board `ws` (for messages).
pub(crate) fn board_name(conn: &Connection, ws: &str) -> Result<String> {
    Ok(workspace_name(conn, ws)?.unwrap_or_else(|| ws.to_string()))
}

/// The personal workspace and every project of this database, the personal one first, then the projects (oldest
/// first).
pub fn list_projects(store: &Store) -> Result<Vec<Project>> {
    all(store.conn(), store.workspace_id())
}

/// A board by id or case-insensitive name (the personal workspace included).
pub fn resolve_project(store: &Store, project: &str) -> Result<Project> {
    find(store.conn(), store.workspace_id(), project)
}

/// The project the app shows ([`CURRENT_PROJECT_SETTING`]; the personal workspace when unset or gone).
pub fn current_project(store: &Store) -> Result<Project> {
    let conn = store.conn();
    let id = current_id(conn, store.workspace_id())?;
    find(conn, store.workspace_id(), &id)
}

/// Makes `project` (id or name) the current project; returns it.
pub fn set_current_project(store: &mut Store, project: &str) -> Result<Project> {
    let p = resolve_project(store, project)?;
    crate::settings::set(store, CURRENT_PROJECT_SETTING, &p.id)?;
    resolve_project(store, &p.id)
}

/// The invitations to this account from the last refresh (newest list the server gave; empty before the first).
pub fn invitations(store: &Store) -> Result<Vec<Invitation>> {
    Ok(state::get(store.conn(), INVITATIONS)?
        .map(|j| parse_list::<ServerInvitation>(&j))
        .unwrap_or_default()
        .into_iter()
        .map(Invitation::from)
        .collect())
}

/// The signed-in account as the sync engine last described it. It is kept in the database, so it is known offline and
/// after a restart: the app signs task updates with its name. `None` in the local profile and before the first sync.
pub fn signed_in_user(store: &Store) -> Result<Option<crate::account::User>> {
    account_user(store.conn())
}

// ------------------------------------------------------------------------------------------------ changes

fn valid_name(name: &str) -> Result<String> {
    let name = collapse_spaces(name);
    if name.is_empty() {
        return Err(Error::Invalid("A project needs a name.".into()));
    }
    if name.chars().count() > MAX_PROJECT_NAME {
        return Err(Error::Invalid(format!(
            "Project names can be at most {MAX_PROJECT_NAME} characters."
        )));
    }
    Ok(name)
}

fn unique_name(conn: &Connection, personal: &str, name: &str, except: Option<&str>) -> Result<()> {
    let k = name_key(name);
    if boards(conn, personal)?
        .iter()
        .any(|(id, n)| Some(id.as_str()) != except && name_key(n) == k)
    {
        return Err(Error::Invalid(format!(
            "There is already a project called \"{name}\". Pick another name."
        )));
    }
    Ok(())
}

/// Creates a project owned by this account (works offline): its `workspaces` row, the default columns and types
/// (random ids) and its `projects` row (`owner`, not registered). The next sync registers it on the server and
/// pushes its board. Only in an account database: the local profile has no projects ([`Error::NeedsAccount`]).
pub fn create_project(store: &mut Store, name: &str) -> Result<Project> {
    if store.account_workspace_id()?.is_none() {
        return Err(Error::NeedsAccount);
    }
    let personal = store.workspace_id().to_string();
    let name = valid_name(name)?;
    let id = crate::new_id();
    store.write(|tx| {
        unique_name(tx, &personal, &name, None)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO workspaces (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![id, name, now],
        )?;
        crate::board::seed(tx, &id)?;
        let user = account_user(tx)?;
        let owner_id = user.as_ref().map(|u| u.id.clone()).unwrap_or_default();
        let members: Vec<ServerMember> = user
            .into_iter()
            .map(|u| ServerMember {
                user_id: u.id,
                name: u.name,
                email: u.email,
                role: Role::Owner,
                joined_at: now,
            })
            .collect();
        tx.execute(
            "INSERT INTO projects (workspace_id, role, owner_id, members, invites, registered, last_pulled_seq)
             VALUES (?1, 'owner', ?2, ?3, '[]', 0, 0)",
            params![id, owner_id, to_json(&members)],
        )?;
        Ok(())
    })?;
    tracing::info!(project = %id, "created a project");
    resolve_project(store, &id)
}

/// The error an editor gets for an owner-only action, naming the owner.
fn not_owner(p: &Project, action: &str) -> Error {
    let owner = p
        .members
        .iter()
        .find(|m| m.role == Role::Owner || m.user_id == p.owner_id)
        .map(|m| {
            if m.name.trim().is_empty() {
                m.email.clone()
            } else if m.email.is_empty() {
                m.name.clone()
            } else {
                format!("{} ({})", m.name, m.email)
            }
        })
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "its owner".into());
    Error::NotOwner {
        project: p.name.clone(),
        owner,
        action: action.to_string(),
    }
}

/// `project` (id or name) when this account owns it, else [`Error::NotOwner`] naming the owner. `action` says what
/// was refused, e.g. "rename it" (owner-only actions: renaming or deleting a project, inviting, cancelling an
/// invitation, removing a member). The personal workspace is always owned.
pub fn require_owner(store: &Store, project: &str, action: &str) -> Result<Project> {
    let p = resolve_project(store, project)?;
    if p.role != Role::Owner {
        return Err(not_owner(&p, action));
    }
    Ok(p)
}

/// Renames a project (owner only; the personal workspace keeps its name). Synced like any change of its
/// `workspaces` row.
pub fn rename_project(store: &mut Store, project: &str, name: &str) -> Result<Project> {
    let p = require_owner(store, project, "rename it")?;
    if p.personal {
        return Err(Error::Invalid(
            "The personal board can't be renamed. Rename one of your projects instead.".into(),
        ));
    }
    let personal = store.workspace_id().to_string();
    let name = valid_name(name)?;
    store.write(|tx| {
        unique_name(tx, &personal, &name, Some(&p.id))?;
        tx.execute(
            "UPDATE workspaces SET name = ?2, updated_at = ?3 WHERE id = ?1",
            params![p.id, name, now_ms()],
        )?;
        Ok(())
    })?;
    resolve_project(store, &p.id)
}

/// Deletes a project created here that the server does not know yet (`registered = false`), with all its rows and
/// without pushing anything. A registered project is deleted on the server (`ApiClient::delete_project`, owner
/// only); the next sync then removes it here.
///
/// The deletion is remembered ([`DELETED_PROJECTS`]): if the server has the project after all (its registration
/// went through but the answer was lost, or a sync cycle was registering it right now), the sync engine deletes it
/// there and never brings it back here.
pub fn delete_unregistered_project(store: &mut Store, project: &str) -> Result<()> {
    let p = require_owner(store, project, "delete it")?;
    if p.personal {
        return Err(Error::Invalid(
            "The personal board can't be deleted.".into(),
        ));
    }
    let on_server = || {
        Error::Invalid(format!(
            "\"{}\" is on the server: delete it there (it then disappears from every member's devices at the next \
             sync).",
            p.name
        ))
    };
    if p.registered {
        return Err(on_server());
    }
    let _quiet = store.sync_suppression().suppress();
    store.write(|tx| {
        // Again inside the transaction: a sync cycle may have registered it since.
        let registered: bool = tx
            .query_row(
                "SELECT registered FROM projects WHERE workspace_id = ?1",
                [&p.id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        if registered {
            return Err(on_server());
        }
        remove_project(tx, &p.id)?;
        let mut ids = deleted_projects(tx)?;
        if !ids.contains(&p.id) {
            ids.push(p.id.clone());
        }
        set_deleted_projects(tx, &ids)
    })
}

/// The projects deleted here while unregistered ([`DELETED_PROJECTS`]).
fn deleted_projects(conn: &Connection) -> Result<Vec<String>> {
    Ok(state::get(conn, DELETED_PROJECTS)?
        .map(|j| parse_list::<String>(&j))
        .unwrap_or_default())
}

fn set_deleted_projects(conn: &Connection, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        state::remove(conn, DELETED_PROJECTS)
    } else {
        state::set(conn, DELETED_PROJECTS, &to_json(&ids))
    }
}

/// Forgets a deletion once the server no longer has the project (its `DELETE` answered, `404` included).
pub(crate) fn forget_deletion(conn: &Connection, id: &str) -> Result<()> {
    let mut ids = deleted_projects(conn)?;
    let before = ids.len();
    ids.retain(|d| d != id);
    if ids.len() != before {
        set_deleted_projects(conn, &ids)?;
    }
    Ok(())
}

fn to_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "[]".into())
}

/// Sets a project's `projects` row from the server's description of it (`registered = 1`); keeps its cursor.
/// Returns whether anything changed.
fn upsert(conn: &Connection, p: &ServerProject) -> Result<bool> {
    let members = to_json(&p.members);
    let invites = to_json(&p.invites);
    let n = conn.execute(
        "INSERT INTO projects (workspace_id, role, owner_id, members, invites, registered, last_pulled_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, 0)
         ON CONFLICT (workspace_id) DO UPDATE SET role = excluded.role, owner_id = excluded.owner_id,
             members = excluded.members, invites = excluded.invites, registered = 1
         WHERE projects.role IS NOT excluded.role OR projects.owner_id IS NOT excluded.owner_id
             OR projects.members IS NOT excluded.members OR projects.invites IS NOT excluded.invites
             OR projects.registered IS NOT 1",
        params![p.id, p.role.as_str(), p.owner_id, members, invites],
    )?;
    Ok(n > 0)
}

/// What a refresh changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Refresh {
    /// Projects new here (joined, or created on another device): placeholders written.
    pub added: usize,
    /// Projects gone (deleted, left, removed): everything of theirs deleted.
    pub removed: usize,
    /// Anything written at all (an idle refresh writes nothing).
    pub changed: bool,
    /// Projects deleted here while unregistered that the server lists as this account's: delete them there.
    pub delete_on_server: Vec<String>,
}

/// Applies `GET /v1/projects` (`docs/sync-protocol.md` → Projects on the client, Refresh), in the caller's
/// transaction with stamping suppressed: every listed project gets its `projects` row; one with no `workspaces` row
/// here gets a placeholder (the server's name, HLC zero, not dirty) and cursor 0; a registered project that is not
/// listed is removed ([`remove_project`]); the invitations are kept for the app. Writes nothing when nothing changed.
pub(crate) fn apply_project_list(
    conn: &Connection,
    personal: &str,
    list: &ProjectList,
) -> Result<Refresh> {
    let mut out = Refresh::default();
    let listed: HashSet<&str> = list.projects.iter().map(|p| p.id.as_str()).collect();
    let deleted = deleted_projects(conn)?;
    for p in &list.projects {
        if p.id.trim().is_empty() || p.id == personal {
            continue;
        }
        if deleted.contains(&p.id) {
            // Deleted here before its registration was confirmed: never back, and gone from the server too.
            if p.role == Role::Owner {
                out.delete_on_server.push(p.id.clone());
            }
            continue;
        }
        let has_row = workspace_name(conn, &p.id)?.is_some();
        if !has_row {
            let now = now_ms();
            conn.execute(
                "INSERT INTO workspaces (id, name, created_at, updated_at, hlc, dirty, version, device_id)
                 VALUES (?1, ?2, ?3, ?3, ?4, 0, 0, '')",
                params![
                    p.id,
                    p.name,
                    if p.created_at > 0 { p.created_at } else { now },
                    crate::sync::Hlc::ZERO.to_string()
                ],
            )?;
            // A fresh cursor: the pull of this cycle fetches the whole board.
            conn.execute(
                "UPDATE projects SET last_pulled_seq = 0 WHERE workspace_id = ?1",
                [&p.id],
            )?;
            out.added += 1;
            out.changed = true;
        }
        out.changed |= upsert(conn, p)?;
    }
    let gone: Vec<String> = registered_projects(conn)?
        .into_iter()
        .map(|(id, _)| id)
        .filter(|id| !listed.contains(id.as_str()))
        .collect();
    for id in gone {
        tracing::info!(project = %id, "the project is gone from the account; removing it here");
        remove_project(conn, &id)?;
        out.removed += 1;
        out.changed = true;
    }
    // A deletion the server has no project for is done.
    let pending: Vec<String> = deleted
        .iter()
        .filter(|id| listed.contains(id.as_str()))
        .cloned()
        .collect();
    if pending.len() != deleted.len() {
        set_deleted_projects(conn, &pending)?;
        out.changed = true;
    }
    let stored = state::get(conn, INVITATIONS)?
        .map(|j| parse_list::<ServerInvitation>(&j))
        .unwrap_or_default();
    if stored != list.invitations {
        if list.invitations.is_empty() {
            state::remove(conn, INVITATIONS)?;
        } else {
            state::set(conn, INVITATIONS, &to_json(&list.invitations))?;
        }
        out.changed = true;
    }
    Ok(out)
}

/// Marks a project registered after `POST /v1/projects` answered, with the server's description of it. A project
/// deleted here meanwhile ([`delete_unregistered_project`] while the request was out) is not brought back: `None`,
/// and the caller deletes it on the server.
pub(crate) fn mark_registered(conn: &Connection, project: &ServerProject) -> Result<Option<bool>> {
    if deleted_projects(conn)?.contains(&project.id) {
        return Ok(None);
    }
    upsert(conn, project).map(Some)
}

/// Remembers the signed-in account (the owner of projects created offline); fills in the owner of projects created
/// before it was known. Writes only when something changed.
pub(crate) fn remember_user(conn: &Connection, user: &crate::account::User) -> Result<bool> {
    let json = serde_json::to_string(user).unwrap_or_default();
    let mut changed = false;
    if state::get(conn, ACCOUNT_USER)?.as_deref() != Some(json.as_str()) {
        state::set(conn, ACCOUNT_USER, &json)?;
        changed = true;
    }
    let owner = ServerMember {
        user_id: user.id.clone(),
        name: user.name.clone(),
        email: user.email.clone(),
        role: Role::Owner,
        joined_at: now_ms(),
    };
    changed |= conn.execute(
        "UPDATE projects SET owner_id = ?1, members = ?2
         WHERE registered = 0 AND role = 'owner' AND owner_id = ''",
        params![user.id, to_json(&vec![owner])],
    )? > 0;
    Ok(changed)
}

/// Removes a project and everything of it from this database: its tasks (and their assignees, updates and custom field
/// values), custom fields, columns, types, people, its `workspaces` row, its pending purges and staged records and its
/// `projects` row. The caller holds stamping suppression, so nothing is pushed for it (the server already dropped it,
/// or never knew it).
pub(crate) fn remove_project(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM board_task_assignees WHERE task_id IN (SELECT id FROM board_tasks WHERE workspace_id = ?1)",
        [id],
    )?;
    for table in [
        "board_field_values",
        "board_fields",
        "board_task_updates",
        "board_tasks",
        "board_columns",
        "board_task_types",
        "people",
        "notes",
    ] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE workspace_id = ?1"),
            [id],
        )?;
    }
    conn.execute("DELETE FROM workspaces WHERE id = ?1", [id])?;
    conn.execute("DELETE FROM sync_purged WHERE workspace_id = ?1", [id])?;
    conn.execute(
        "DELETE FROM sync_inbox WHERE json_extract(record, '$.workspace_id') = ?1",
        [id],
    )?;
    conn.execute("DELETE FROM projects WHERE workspace_id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account_store() -> Store {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        let store = Store::open_account(&path, "0190a5d0-0000-7000-8000-000000000001").unwrap();
        // Keep the directory alive for the test's duration.
        std::mem::forget(dir);
        store
    }

    #[test]
    fn the_local_profile_has_no_projects() {
        let mut store = Store::open_in_memory().unwrap();
        let e = create_project(&mut store, "Website").unwrap_err();
        assert_eq!(e.code(), "needs_account");
        assert!(e.to_string().contains("Sign in"), "{e}");
        let all = list_projects(&store).unwrap();
        assert_eq!(all.len(), 1);
        assert!(all[0].personal && all[0].current && !all[0].registered);
        assert_eq!(
            resolve_project(&store, "personal").unwrap().id,
            store.workspace_id()
        );
    }

    #[test]
    fn create_rename_and_choose_the_current_project() {
        let mut store = account_store();
        let p = create_project(&mut store, "  Website ").unwrap();
        assert_eq!(p.name, "Website");
        assert_eq!(p.role, Role::Owner);
        assert!(!p.registered && !p.current && !p.personal);
        // Its board is seeded.
        let cols = crate::board::list_columns(&store, Some("website")).unwrap();
        assert_eq!(cols.len(), crate::board::DEFAULT_COLUMNS.len());
        assert!(
            create_project(&mut store, "WEBSITE").is_err(),
            "names are unique"
        );
        let p = rename_project(&mut store, "Website", "Site").unwrap();
        assert_eq!(p.name, "Site");
        assert!(rename_project(&mut store, "Personal", "Mine").is_err());

        assert!(current_project(&store).unwrap().personal);
        set_current_project(&mut store, "site").unwrap();
        assert_eq!(current_project(&store).unwrap().id, p.id);
        let e = set_current_project(&mut store, "Nope").unwrap_err();
        assert!(
            e.to_string().contains("Valid projects: Personal, Site"),
            "{e}"
        );

        // A current project that is gone falls back to the personal workspace.
        delete_unregistered_project(&mut store, &p.id).unwrap();
        assert!(current_project(&store).unwrap().personal);
        assert_eq!(list_projects(&store).unwrap().len(), 1);
        let left: i64 = store
            .conn()
            .query_row(
                "SELECT (SELECT count(*) FROM board_columns WHERE workspace_id = ?1)
                      + (SELECT count(*) FROM sync_purged WHERE workspace_id = ?1)",
                [&p.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "everything removed, nothing to push");
    }

    #[test]
    fn editors_are_told_who_the_owner_is() {
        let mut store = account_store();
        let personal = store.workspace_id().to_string();
        let list = ProjectList {
            projects: vec![ServerProject {
                id: "0190a5d0-0000-7000-8000-0000000000aa".into(),
                name: "Shared".into(),
                role: Role::Editor,
                owner_id: "u-ada".into(),
                members: vec![
                    ServerMember {
                        user_id: "u-ada".into(),
                        name: "Ada".into(),
                        email: "ada@example.com".into(),
                        role: Role::Owner,
                        joined_at: 1,
                    },
                    ServerMember {
                        user_id: "u-bo".into(),
                        name: "Bo".into(),
                        email: "bo@example.com".into(),
                        role: Role::Editor,
                        joined_at: 2,
                    },
                ],
                invites: vec![],
                created_at: 1,
            }],
            invitations: vec![],
        };
        let refresh = {
            let _quiet = store.sync_suppression().suppress();
            store
                .write(|tx| apply_project_list(tx, &personal, &list))
                .unwrap()
        };
        assert_eq!(refresh.added, 1);
        assert!(has_shared_project(&store).unwrap());
        let e = rename_project(&mut store, "Shared", "Mine").unwrap_err();
        assert_eq!(e.code(), "not_owner");
        assert!(e.to_string().contains("Ada (ada@example.com)"), "{e}");
        // An idle refresh writes nothing.
        let again = {
            let _quiet = store.sync_suppression().suppress();
            store
                .write(|tx| apply_project_list(tx, &personal, &list))
                .unwrap()
        };
        assert!(!again.changed);
    }
}
