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

/// The shortest and the longest project code (characters).
pub const MIN_PROJECT_CODE: usize = 2;
pub const MAX_PROJECT_CODE: usize = 10;

/// The longest emoji icon (characters): one emoji, with its modifiers and joiners.
pub const MAX_EMOJI_ICON: usize = 16;

/// The longest image icon (bytes of its `data:` URL). The app shrinks an image to 128×128 before saving it.
pub const MAX_IMAGE_ICON: usize = 96 * 1024;

/// A board this database holds: the personal workspace or a project.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// The workspace id.
    pub id: String,
    pub name: String,
    /// The project's short code, upper case (e.g. `WEB`); `""` = none (the personal workspace, a project from before
    /// codes). Unique among the boards of this database; a board reference may name it.
    pub code: String,
    /// The project's icon: `emoji:<text>`, a `data:image/…;base64,…` URL, or `""` = none.
    pub icon: String,
    /// The personal workspace (private; holds the notes; can't be shared, renamed or deleted).
    pub personal: bool,
    /// This account's role (`owner` for the personal workspace).
    pub role: Role,
    /// This account's person on the board (assigning a task to it assigns this account; a developer sees only those
    /// tasks); `""` for the personal workspace or while the account is unknown.
    pub person_id: String,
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
    /// The member's person on the project's board ([`member_person_id`]): assigning a task to it assigns the member.
    pub person_id: String,
}

/// A pending invitation of a project.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub email: String,
    pub invited_at: i64,
    /// The role joining gives.
    pub role: Role,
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
    /// The role joining gives.
    pub role: Role,
}

impl Member {
    fn of(project_id: &str, m: ServerMember) -> Self {
        Member {
            person_id: member_person_id(project_id, &m.user_id).unwrap_or_default(),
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
            role: i.role,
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
            role: i.role,
        }
    }
}

/// The id of a member's person on a project's board: UUID v5 with the project id as namespace and
/// `people/member/<user id>` as name, the server's and every client's (`docs/sync-protocol.md` → Roles). `None` when
/// the project id is not a UUID.
pub fn member_person_id(project_id: &str, user_id: &str) -> Option<String> {
    let namespace = uuid::Uuid::parse_str(project_id).ok()?;
    Some(uuid::Uuid::new_v5(&namespace, format!("people/member/{user_id}").as_bytes()).to_string())
}

/// Whether the board `ws` is a project (shared or to be shared), not the personal workspace.
pub(crate) fn is_project(conn: &Connection, ws: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM projects WHERE workspace_id = ?1")?
        .query_row([ws], |_| Ok(()))
        .optional()?
        .is_some())
}

/// The people tasks of the board `ws` may be given to (D123): on a project, its members' people (this account's
/// own included, even before the project is registered); `None` on the personal workspace, where anyone goes.
pub(crate) fn member_people(conn: &Connection, ws: &str) -> Result<Option<Vec<String>>> {
    let members: Option<String> = conn
        .prepare_cached("SELECT members FROM projects WHERE workspace_id = ?1")?
        .query_row([ws], |r| r.get(0))
        .optional()?;
    let Some(members) = members else {
        return Ok(None);
    };
    let mut ids: Vec<String> = parse_list::<ServerMember>(&members)
        .iter()
        .filter_map(|m| member_person_id(ws, &m.user_id))
        .collect();
    if let Some(me) = account_user(conn)?.and_then(|u| member_person_id(ws, &u.id)) {
        if !ids.contains(&me) {
            ids.push(me);
        }
    }
    Ok(Some(ids))
}

/// Who acts on the board `ws` (D122): the name written as a task's creator, an update's author or a column change's,
/// and that person's id on the board. `author` (set on the store, e.g. "Claude") wins, with no person; else the
/// signed-in account (its name, else its address), whose person is its member person on a project and none on the
/// personal workspace; the local profile has neither.
pub(crate) fn actor(conn: &Connection, author: Option<&str>, ws: &str) -> Result<(String, String)> {
    if let Some(name) = author.map(collapse_spaces).filter(|n| !n.is_empty()) {
        return Ok((name, String::new()));
    }
    let Some(user) = account_user(conn)? else {
        return Ok((String::new(), String::new()));
    };
    let name = match collapse_spaces(&user.name) {
        n if n.is_empty() => user.email.trim().to_string(),
        n => n,
    };
    let person = if is_project(conn, ws)? {
        member_person_id(ws, &user.id).unwrap_or_default()
    } else {
        String::new()
    };
    Ok((name, person))
}

/// This account's role on the board `ws`: the owner of the personal workspace and of anything not a project here.
pub(crate) fn role_on(conn: &Connection, ws: &str) -> Result<Role> {
    let role: Option<String> = conn
        .prepare_cached("SELECT role FROM projects WHERE workspace_id = ?1")?
        .query_row([ws], |r| r.get(0))
        .optional()?;
    Ok(role.as_deref().map_or(Role::Owner, Role::parse))
}

/// Refuses `action` (e.g. "change its columns") on the board `ws` when this account is a developer there: a
/// developer changes only the tasks assigned to it, and the server would refuse the change anyway (D3: the message
/// says who can).
pub(crate) fn require_manager(conn: &Connection, ws: &str, action: &str) -> Result<()> {
    if role_on(conn, ws)? != Role::Developer {
        return Ok(());
    }
    Err(Error::Invalid(format!(
        "You're a developer on “{}”, so you can't {action}. Its owner or a manager can.",
        board_name(conn, ws)?
    )))
}

/// This account's person on the board `ws` when it is a developer there (its new tasks are assigned to it).
pub(crate) fn developer_person(conn: &Connection, ws: &str) -> Result<Option<String>> {
    if role_on(conn, ws)? != Role::Developer {
        return Ok(None);
    }
    Ok(account_user(conn)?.and_then(|u| member_person_id(ws, &u.id)))
}

// ------------------------------------------------------------------------------------------------ reading

/// One row of `projects` with its workspace's name, code and icon.
struct Row {
    id: String,
    name: String,
    code: String,
    icon: String,
    role: String,
    owner_id: String,
    members: String,
    invites: String,
    registered: bool,
}

fn rows(conn: &Connection) -> Result<Vec<Row>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.workspace_id, coalesce(w.name, ''), coalesce(w.code, ''), coalesce(w.icon, ''), p.role,
                p.owner_id, p.members, p.invites, p.registered
         FROM projects p LEFT JOIN workspaces w ON w.id = p.workspace_id
         ORDER BY coalesce(w.created_at, 0), p.workspace_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Row {
            id: r.get(0)?,
            name: r.get(1)?,
            code: r.get(2)?,
            icon: r.get(3)?,
            role: r.get(4)?,
            owner_id: r.get(5)?,
            members: r.get(6)?,
            invites: r.get(7)?,
            registered: r.get::<_, i64>(8)? != 0,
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

/// A board as a reference names it: its id, name and code.
pub(crate) struct BoardRef {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) code: String,
}

impl BoardRef {
    /// How an error message lists it: `Website (WEB)`, or the name alone.
    fn label(&self) -> String {
        if self.code.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.code)
        }
    }
}

/// Every board of the database: the personal workspace first, then the projects (oldest first).
/// Every board of the database: the personal workspace first, then the projects (oldest first).
pub(crate) fn boards(conn: &Connection, personal: &str) -> Result<Vec<BoardRef>> {
    let mut out = vec![BoardRef {
        id: personal.to_string(),
        name: workspace_name(conn, personal)?.unwrap_or_else(|| "Personal".into()),
        code: String::new(),
    }];
    out.extend(rows(conn)?.into_iter().map(|r| BoardRef {
        id: r.id,
        name: r.name,
        code: r.code,
    }));
    Ok(out)
}

/// The id of the board `key` names (`docs/ipc.md` → Projects): its id; else its code (case-insensitive; a code wins
/// over another board's name); else its name (case-insensitive). Errors list the boards with their codes.
fn lookup(conn: &Connection, personal: &str, key: &str) -> Result<String> {
    let key = key.trim();
    let all = boards(conn, personal)?;
    if let Some(b) = all.iter().find(|b| b.id == key) {
        return Ok(b.id.clone());
    }
    let k = name_key(key);
    // Codes are unique among the boards created or renamed here, but a project joined from another account may
    // bring a code this database already has: two of them are ambiguous, like two names.
    let by_code: Vec<&BoardRef> = all
        .iter()
        .filter(|b| !b.code.is_empty() && name_key(&b.code) == k)
        .collect();
    let matches: Vec<&BoardRef> = if by_code.is_empty() {
        all.iter().filter(|b| name_key(&b.name) == k).collect()
    } else {
        by_code
    };
    match matches.as_slice() {
        [one] => Ok(one.id.clone()),
        [] => Err(Error::not_found(
            "project",
            key,
            all.iter().map(BoardRef::label).collect(),
        )),
        many => Err(Error::Ambiguous {
            kind: "project",
            query: key.to_string(),
            candidates: many
                .iter()
                .map(|b| format!("\"{}\" ({})", b.label(), b.id))
                .collect(),
        }),
    }
}

/// The ids of every board of the database: the personal workspace first, then the projects (oldest first).
pub(crate) fn board_ids(conn: &Connection, personal: &str) -> Result<Vec<String>> {
    Ok(boards(conn, personal)?.into_iter().map(|b| b.id).collect())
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
        code: String::new(),
        icon: String::new(),
        personal: true,
        role: Role::Owner,
        person_id: String::new(),
        owner_id: account_user(conn)?.map(|u| u.id).unwrap_or_default(),
        members: Vec::new(),
        invites: Vec::new(),
        registered: account,
        current: current == personal,
    }];
    let me = account_user(conn)?.map(|u| u.id);
    for r in rows(conn)? {
        out.push(Project {
            current: current == r.id,
            person_id: me
                .as_deref()
                .and_then(|u| member_person_id(&r.id, u))
                .unwrap_or_default(),
            members: parse_list::<ServerMember>(&r.members)
                .into_iter()
                .map(|m| Member::of(&r.id, m))
                .collect(),
            id: r.id,
            name: r.name,
            code: r.code,
            icon: r.icon,
            personal: false,
            role: Role::parse(&r.role),
            owner_id: r.owner_id,
            invites: parse_list::<ServerInvite>(&r.invites)
                .into_iter()
                .map(Invite::from)
                .collect(),
            registered: r.registered,
        });
    }
    Ok(out)
}

/// Finds a board by id, code or name (see [`lookup`]).
fn find(conn: &Connection, personal: &str, key: &str) -> Result<Project> {
    let id = lookup(conn, personal, key)?;
    all(conn, personal)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| Error::not_found("project", key, Vec::new()))
}

/// The workspace a board call works on: `project` (id, code or case-insensitive name, see [`lookup`]; `None` or
/// blank = the current project).
pub(crate) fn scope(conn: &Connection, personal: &str, project: Option<&str>) -> Result<String> {
    match project.map(str::trim).filter(|p| !p.is_empty()) {
        None => current_id(conn, personal),
        Some(key) => {
            // The common cases without loading every board.
            if key == personal || held_projects(conn)?.iter().any(|id| id == key) {
                return Ok(key.to_string());
            }
            lookup(conn, personal, key)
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

/// A board by id, code or case-insensitive name (the personal workspace included).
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
        .any(|b| Some(b.id.as_str()) != except && name_key(&b.name) == k)
    {
        return Err(Error::Invalid(format!(
            "There is already a project called \"{name}\". Pick another name."
        )));
    }
    Ok(())
}

/// A project code as stored: trimmed and upper case; 2–10 characters A–Z / 0–9, starting with a letter.
pub fn valid_code(code: &str) -> Result<String> {
    let code = code.trim().to_uppercase();
    if code.is_empty() {
        return Err(Error::Invalid(
            "A project needs a code: 2 to 10 letters or digits, e.g. WEB or APP2.".into(),
        ));
    }
    let n = code.chars().count();
    let ascii = code
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    if !(MIN_PROJECT_CODE..=MAX_PROJECT_CODE).contains(&n)
        || !ascii
        || !code.starts_with(|c: char| c.is_ascii_uppercase())
    {
        return Err(Error::Invalid(format!(
            "\"{code}\" can't be a project code: use {MIN_PROJECT_CODE} to {MAX_PROJECT_CODE} letters A–Z or digits, \
             starting with a letter, e.g. WEB or APP2."
        )));
    }
    Ok(code)
}

fn unique_code(conn: &Connection, personal: &str, code: &str, except: Option<&str>) -> Result<()> {
    if let Some(b) = boards(conn, personal)?
        .iter()
        .find(|b| Some(b.id.as_str()) != except && b.code == code)
    {
        return Err(Error::Invalid(format!(
            "\"{}\" already has the code {code}. Pick another code.",
            b.name
        )));
    }
    Ok(())
}

/// A project icon as stored: `""` (none), `emoji:<text>` (one emoji: at most [`MAX_EMOJI_ICON`] characters, no
/// letters, digits or spaces), or a `data:image/png|jpeg|webp;base64,…` URL of at most [`MAX_IMAGE_ICON`] bytes.
pub fn valid_icon(icon: &str) -> Result<String> {
    let icon = icon.trim();
    if icon.is_empty() {
        return Ok(String::new());
    }
    if let Some(emoji) = icon.strip_prefix("emoji:") {
        let emoji = emoji.trim();
        let n = emoji.chars().count();
        if n == 0
            || n > MAX_EMOJI_ICON
            || emoji
                .chars()
                .any(|c| c.is_alphanumeric() || c.is_whitespace() || c.is_control())
        {
            return Err(Error::Invalid(
                "An emoji icon is one emoji (no letters, digits or spaces). Pick one from the list.".into(),
            ));
        }
        return Ok(format!("emoji:{emoji}"));
    }
    if let Some(rest) = icon.strip_prefix("data:image/") {
        let base64_ok = ["png;base64,", "jpeg;base64,", "webp;base64,"]
            .iter()
            .find_map(|p| rest.strip_prefix(p))
            .is_some_and(|b| {
                !b.is_empty()
                    && b.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
            });
        if !base64_ok {
            return Err(Error::Invalid(
                "An image icon must be a PNG, JPEG or WebP image. Pick another file.".into(),
            ));
        }
        if icon.len() > MAX_IMAGE_ICON {
            return Err(Error::Invalid(format!(
                "That image is too big for an icon (at most {} KB once shrunk). Pick a simpler image.",
                MAX_IMAGE_ICON / 1024
            )));
        }
        return Ok(icon.to_string());
    }
    Err(Error::Invalid(
        "An icon is an emoji or a PNG, JPEG or WebP image.".into(),
    ))
}

/// Creates a project owned by this account (works offline): its `workspaces` row (name, code, icon), the default
/// columns and types (random ids) and its `projects` row (`owner`, not registered). The next sync registers it on the
/// server and pushes its board. Only in an account database: the local profile has no projects
/// ([`Error::NeedsAccount`]). `code` is required ([`valid_code`], unique here); `icon` may be `""` ([`valid_icon`]).
pub fn create_project(store: &mut Store, name: &str, code: &str, icon: &str) -> Result<Project> {
    if store.account_workspace_id()?.is_none() {
        return Err(Error::NeedsAccount);
    }
    let personal = store.workspace_id().to_string();
    let name = valid_name(name)?;
    let code = valid_code(code)?;
    let icon = valid_icon(icon)?;
    let id = crate::new_id();
    store.write(|tx| {
        unique_name(tx, &personal, &name, None)?;
        unique_code(tx, &personal, &code, None)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO workspaces (id, name, code, icon, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, name, code, icon, now],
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
    update_project(
        store,
        project,
        ProjectPatch {
            name: Some(name.to_string()),
            ..Default::default()
        },
    )
}

/// A partial change of a project's settings: `None` leaves a setting as it is.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPatch {
    pub name: Option<String>,
    /// [`valid_code`]; a code can be changed but not removed.
    pub code: Option<String>,
    /// [`valid_icon`]; `""` removes the icon.
    pub icon: Option<String>,
}

/// Changes a project's name, code or icon (owner only; the personal board has none of them to change). Synced like
/// any change of its `workspaces` row.
pub fn update_project(store: &mut Store, project: &str, patch: ProjectPatch) -> Result<Project> {
    let action = match (&patch.name, &patch.code, &patch.icon) {
        (Some(_), None, None) => "rename it",
        (None, Some(_), None) => "change its code",
        (None, None, Some(_)) => "change its icon",
        _ => "change its settings",
    };
    let p = require_owner(store, project, action)?;
    if p.personal {
        return Err(Error::Invalid(
            "The personal board has no name, code or icon to change. Change one of your projects instead.".into(),
        ));
    }
    let personal = store.workspace_id().to_string();
    let name = patch.name.as_deref().map(valid_name).transpose()?;
    let code = patch.code.as_deref().map(valid_code).transpose()?;
    let icon = patch.icon.as_deref().map(valid_icon).transpose()?;
    store.write(|tx| {
        if let Some(name) = &name {
            unique_name(tx, &personal, name, Some(&p.id))?;
        }
        if let Some(code) = &code {
            unique_code(tx, &personal, code, Some(&p.id))?;
        }
        tx.execute(
            "UPDATE workspaces SET name = coalesce(?2, name), code = coalesce(?3, code), icon = coalesce(?4, icon),
                 updated_at = ?5
             WHERE id = ?1",
            params![p.id, name, code, icon, now_ms()],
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
        let e = create_project(&mut store, "Website", "WEBSITE", "").unwrap_err();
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
        let p = create_project(&mut store, "  Website ", "WEBSITE", "").unwrap();
        assert_eq!(p.name, "Website");
        assert_eq!(p.role, Role::Owner);
        assert!(!p.registered && !p.current && !p.personal);
        // Its board is seeded.
        let cols = crate::board::list_columns(&store, Some("website")).unwrap();
        assert_eq!(cols.len(), crate::board::DEFAULT_COLUMNS.len());
        assert!(
            create_project(&mut store, "WEBSITE", "WEBSITE", "").is_err(),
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
    fn codes_are_checked_unique_and_name_their_project() {
        let mut store = account_store();
        for bad in ["", " ", "W", "1WEB", "WEB-SITE", "ÉCOLE", "ABCDEFGHIJK"] {
            let e = create_project(&mut store, "Website", bad, "").unwrap_err();
            assert_eq!(e.code(), "invalid", "{bad:?}");
        }
        let web = create_project(&mut store, "Website", " web ", "").unwrap();
        assert_eq!(web.code, "WEB");
        let e = create_project(&mut store, "Web shop", "Web", "").unwrap_err();
        assert!(
            e.to_string()
                .contains("\"Website\" already has the code WEB"),
            "{e}"
        );
        let beta = create_project(&mut store, "Beta", "B2", "").unwrap();
        // A code wins over another board's name.
        let alpha = create_project(&mut store, "Alpha", "BETA", "").unwrap();
        assert_eq!(resolve_project(&store, "web").unwrap().id, web.id);
        assert_eq!(resolve_project(&store, "beta").unwrap().id, alpha.id);
        assert_eq!(resolve_project(&store, "b2").unwrap().id, beta.id);
        assert_eq!(
            scope(store.conn(), store.workspace_id(), Some("WEB")).unwrap(),
            web.id
        );
        let e = resolve_project(&store, "Nope").unwrap_err();
        assert!(
            e.to_string()
                .contains("Valid projects: Personal, Website (WEB), Beta (B2), Alpha (BETA)"),
            "{e}"
        );

        // The owner changes the code; the old one names nothing any more.
        let web = update_project(
            &mut store,
            "WEB",
            ProjectPatch {
                code: Some("site".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(web.code, "SITE");
        assert!(resolve_project(&store, "WEB").is_err());
        assert!(update_project(
            &mut store,
            "SITE",
            ProjectPatch {
                code: Some("B2".into()),
                ..Default::default()
            },
        )
        .is_err());
        assert!(update_project(
            &mut store,
            "SITE",
            ProjectPatch {
                code: Some(String::new()),
                ..Default::default()
            },
        )
        .is_err());
        // Two boards with one code (a project joined from another account may bring one) are ambiguous.
        store
            .conn()
            .execute(
                "UPDATE workspaces SET code = 'SITE' WHERE id = ?1",
                [&beta.id],
            )
            .unwrap();
        assert_eq!(
            resolve_project(&store, "site").unwrap_err().code(),
            "ambiguous"
        );
    }

    #[test]
    fn icons_are_an_emoji_or_a_small_image() {
        let mut store = account_store();
        let p = create_project(&mut store, "Website", "WEB", "emoji:\u{1F680}").unwrap();
        assert_eq!(p.icon, "emoji:\u{1F680}");
        let png = "data:image/png;base64,iVBORw0KGgo=";
        let p = update_project(
            &mut store,
            "WEB",
            ProjectPatch {
                icon: Some(png.into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(p.icon, png);
        for bad in [
            "emoji:",
            "emoji:abc",
            "emoji:\u{1F680} x",
            "rocket",
            "data:image/gif;base64,R0lGOD==",
            "data:image/png;base64,<script>",
            "data:text/html;base64,PGh0bWw+",
        ] {
            let e = update_project(
                &mut store,
                "WEB",
                ProjectPatch {
                    icon: Some(bad.into()),
                    ..Default::default()
                },
            )
            .unwrap_err();
            assert_eq!(e.code(), "invalid", "{bad:?}");
        }
        let huge = format!("data:image/png;base64,{}", "A".repeat(MAX_IMAGE_ICON));
        assert!(valid_icon(&huge).is_err());
        let p = update_project(
            &mut store,
            "WEB",
            ProjectPatch {
                icon: Some(String::new()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(p.icon, "");
        // The personal board has no code or icon.
        let e = update_project(
            &mut store,
            "Personal",
            ProjectPatch {
                icon: Some("emoji:\u{1F680}".into()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(e.code(), "invalid");
    }

    /// A developer (protocol 4) changes tasks only: the board's structure and deleting are refused here, with who can
    /// do it; its new tasks are assigned to its member person, or it would never see them.
    #[test]
    fn developers_change_only_tasks_and_their_tasks_are_assigned_to_them() {
        use crate::board::{self, NewTask, TaskPatch};
        const P: &str = "0190a5d0-0000-7000-8000-0000000000bb";
        let mut store = account_store();
        let personal = store.workspace_id().to_string();
        let bo = crate::account::User {
            id: "0190a5d0-0000-7000-8000-0000000000b0".into(),
            email: "bo@example.com".into(),
            name: "Bo".into(),
            workspace_id: personal.clone(),
            created_at: 1,
            ..Default::default()
        };
        state::set(
            store.conn(),
            ACCOUNT_USER,
            &serde_json::to_string(&bo).unwrap(),
        )
        .unwrap();
        let member = |user_id: &str, name: &str, role: Role| ServerMember {
            user_id: user_id.into(),
            name: name.into(),
            email: format!("{}@example.com", name.to_lowercase()),
            role,
            joined_at: 1,
        };
        let list = ProjectList {
            projects: vec![ServerProject {
                id: P.into(),
                name: "Shared".into(),
                role: Role::Developer,
                owner_id: "u-ada".into(),
                members: vec![
                    member("u-ada", "Ada", Role::Owner),
                    member(&bo.id, "Bo", Role::Developer),
                ],
                invites: vec![],
                created_at: 1,
            }],
            invitations: vec![],
        };
        {
            let _quiet = store.sync_suppression().suppress();
            store
                .write(|tx| apply_project_list(tx, &personal, &list))
                .unwrap();
        }
        // The board as pulled: a column and Bo's member person.
        let me = member_person_id(P, &bo.id).unwrap();
        store
            .conn()
            .execute_batch(&format!(
                "INSERT INTO board_columns (id, workspace_id, created_at, updated_at, name, color, sort_key)
                 VALUES ('c1', '{P}', 1, 1, 'Todo', 'pencil', 'U');
                 INSERT INTO people (id, workspace_id, created_at, updated_at, name) VALUES ('{me}', '{P}', 1, 1, 'Bo');"
            ))
            .unwrap();
        let p = resolve_project(&store, "Shared").unwrap();
        assert_eq!(
            (p.role, p.person_id.as_str()),
            (Role::Developer, me.as_str())
        );
        assert_eq!(p.members[1].person_id, me);
        assert_eq!(
            p.members[0].person_id,
            member_person_id(P, "u-ada").unwrap()
        );

        let refused = |e: Error| {
            assert_eq!(e.code(), "invalid", "{e}");
            assert!(
                e.to_string()
                    .starts_with("You're a developer on “Shared”, so you can't"),
                "{e}"
            );
            assert!(
                e.to_string().ends_with("Its owner or a manager can."),
                "{e}"
            );
        };
        refused(board::create_column(&mut store, Some(P), "Mine", None, None).unwrap_err());
        refused(board::create_type(&mut store, Some(P), "Spike", None).unwrap_err());
        // Nobody outside the project can be named (D123).
        let e = board::create_task(
            &mut store,
            Some(P),
            NewTask {
                title: "For someone new".into(),
                assignees: vec!["Someone".into()],
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(
            e.to_string().starts_with(
                "Tasks on “Shared” go to its members, and “Someone” isn't one. Its members: Bo."
            ),
            "{e}"
        );

        // Bo's new task is assigned to Bo; Bo edits it but never deletes it.
        let t = board::create_task(
            &mut store,
            Some(P),
            NewTask {
                title: "Found a bug".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            t.assignees
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            [me.as_str()]
        );
        board::update_task(
            &mut store,
            Some(P),
            &t.id,
            TaskPatch {
                title: Some("Found a bug, fixing".into()),
                ..Default::default()
            },
        )
        .unwrap();
        refused(board::delete_task(&mut store, Some(P), &t.id).unwrap_err());
        refused(board::empty_trash(&mut store, Some(P)).unwrap_err());

        // Bo's own board is Bo's.
        board::create_column(&mut store, None, "Mine", None, None).unwrap();
    }

    #[test]
    fn editors_are_told_who_the_owner_is() {
        let mut store = account_store();
        let personal = store.workspace_id().to_string();
        let list = ProjectList {
            projects: vec![ServerProject {
                id: "0190a5d0-0000-7000-8000-0000000000aa".into(),
                name: "Shared".into(),
                role: Role::Manager,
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
                        role: Role::Manager,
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
        for patch in [
            ProjectPatch {
                code: Some("MINE".into()),
                ..Default::default()
            },
            ProjectPatch {
                icon: Some("emoji:\u{1F680}".into()),
                ..Default::default()
            },
        ] {
            let e = update_project(&mut store, "Shared", patch).unwrap_err();
            assert_eq!(e.code(), "not_owner", "{e}");
        }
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
