//! `/v1/projects/*` (protocol version 3) — projects: workspaces an owner shares with other accounts
//! (docs/sync-protocol.md → Projects).
//!
//! A project's id is its workspace id, created by the owner's client and registered here. Members are kept by user
//! id (`project_members`, the owner included with role `owner`); invitations wait by email address
//! (`project_invites`) until the account with that current address joins or declines. A project's records live in
//! `project_records`, once per project ([`crate::sync`]).
//!
//! Every action that changes who may write a project locks the project's row (`FOR NO KEY UPDATE`), like a push to
//! it does, so a push and a removal (or a deletion) are serialized: a member removed a moment ago is refused at once.
//! A project the caller is not a member of answers `404` (it is not told apart from one that does not exist); a
//! member calling an owner's route gets `403`.
//!
//! Roles (version 4, DECISIONS D100): the owner; managers (stored as `editor`, the only role version 3 knows), who
//! change every record but the project's own; developers (`project_members.developer`), who see and change only the
//! tasks assigned to their member person ([`member_person_id`], see [`crate::sync`]). A version-3 request sees
//! `editor` for both.
//!
//! A project's people are its members' people, written by the server only: a person a client pushes is refused, a
//! task keeps only the project's live people in its `assignees` ([`keep_live_assignees`]), and the free-text people
//! clients created before are deleted at start ([`remove_free_people`]). A member person shows the account's avatar
//! ([`crate::avatar`]).

use std::collections::{HashMap, HashSet};

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::error::ApiError;
use crate::extract::{ApiJson, ApiPath, AuthUser};
use crate::mail::{Email, Invitation, Locale};
use crate::merge::{stamp, Version};
use crate::notifications::{self, Event, What};
use crate::oauth::normalize_email;
use crate::protocol::{ClientProtocol, PROJECTS_SINCE, ROLES_SINCE};
use crate::state::AppState;
use crate::sync::{
    load_entity, parse_workspace_id, resequence_children, store_version, Stored, Stream, ASSIGNEES,
    BOARD_TASKS, PEOPLE, WORKSPACES,
};

/// Projects one account may own.
pub const MAX_OWNED_PROJECTS: i64 = 100;
/// Members (the owner included) and pending invitations of one project, together.
pub const MAX_MEMBERS_AND_INVITES: i64 = 50;
/// Longest project name after trimming, in characters.
pub const MAX_NAME_CHARS: usize = 100;
/// Shortest and longest invited address, in characters.
pub const EMAIL_CHARS: std::ops::RangeInclusive<usize> = 3..=254;

/// The stamp of the `workspaces` record registration stores: the lowest, so any change by the owner wins over it.
pub const REGISTRATION_HLC: &str = "000000000000000-00000";
pub const REGISTRATION_DEVICE: &str = "server";

pub const PROJECT_NOT_FOUND: &str = "This project does not exist, or you are not a member of it.";
pub const NO_INVITATION: &str =
    "There is no pending invitation to this project for your email address.";
pub const NOT_A_MEMBER: &str = "That account is not a member of this project.";
pub const ID_IN_USE: &str =
    "This project id is already in use. Create the project again to get a new id.";
pub const ALREADY_MEMBER: &str =
    "Someone with this email address is already a member of this project.";

pub const NOT_A_ROLE: &str = "role must be \"manager\" or \"developer\".";
pub const OWNER_ROLE: &str =
    "The owner's role can't change: the owner keeps every right on the project.";

/// A member's role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The account that registered the project; exactly one.
    Owner,
    /// Changes every record of the project except its own `workspaces` record. Stored as `editor`; the role of every
    /// member before version 4.
    Manager,
    /// Sees and changes only the tasks assigned to its member person; never deletes a task or changes the board.
    Developer,
}

impl Role {
    /// From `project_members.role` / `.developer` (and an invitation's `developer`).
    fn from_db(role: &str, developer: bool) -> Role {
        match role {
            "owner" => Role::Owner,
            _ if developer => Role::Developer,
            _ => Role::Manager,
        }
    }

    /// The name a request in `version` sees: version 3 knows `owner` and `editor` only.
    pub fn wire(self, version: u32) -> &'static str {
        match (self, version >= ROLES_SINCE) {
            (Role::Owner, _) => "owner",
            (_, false) => "editor",
            (Role::Manager, true) => "manager",
            (Role::Developer, true) => "developer",
        }
    }

    /// A role a member can be given (`editor` is an older name of `manager`).
    pub fn given(raw: &str) -> Result<Role, ApiError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "manager" | "editor" => Ok(Role::Manager),
            "developer" => Ok(Role::Developer),
            _ => Err(ApiError::field("role", NOT_A_ROLE)),
        }
    }

    fn is_developer(self) -> bool {
        self == Role::Developer
    }
}

/// The id of a member's `people` record in a project: UUID v5 with the project id as namespace and
/// `people/member/<user id>` as name, so every client computes it (docs/sync-protocol.md → Roles).
pub fn member_person_id(project_id: Uuid, user_id: Uuid) -> Uuid {
    Uuid::new_v5(&project_id, format!("people/member/{user_id}").as_bytes())
}

// ---------------------------------------------------------------------------------------------------------------
// Wire objects
// ---------------------------------------------------------------------------------------------------------------

/// `Project`, as the caller sees it.
#[derive(Debug, Serialize)]
pub struct ProjectJson {
    pub id: Uuid,
    pub name: String,
    /// The caller's role, as its version names it ([`Role::wire`]).
    pub role: &'static str,
    pub owner_id: Uuid,
    /// The owner first, then by `joined_at`.
    pub members: Vec<MemberJson>,
    /// Pending, oldest first.
    pub invites: Vec<InviteJson>,
    pub created_at: i64,
}

#[derive(Debug, Serialize)]
pub struct MemberJson {
    pub user_id: Uuid,
    pub name: String,
    pub email: String,
    pub role: &'static str,
    pub joined_at: i64,
}

#[derive(Debug, Serialize)]
pub struct InviteJson {
    pub email: String,
    pub invited_at: i64,
    /// The role joining gives ([`Role::wire`]; version 3 sees `editor`).
    pub role: &'static str,
}

/// An invitation addressed to the caller.
#[derive(Debug, Serialize)]
pub struct InvitationJson {
    pub project_id: Uuid,
    pub project_name: String,
    pub invited_by: InviterJson,
    pub invited_at: i64,
    /// The role joining gives.
    pub role: &'static str,
}

#[derive(Debug, Serialize)]
pub struct InviterJson {
    pub name: String,
    pub email: String,
}

#[derive(Debug, Serialize)]
pub struct ListResponse {
    pub projects: Vec<ProjectJson>,
    pub invitations: Vec<InvitationJson>,
}

#[derive(Debug, Serialize)]
pub struct ProjectEnvelope {
    pub project: ProjectJson,
}

#[derive(Debug, Serialize)]
pub struct InviteEnvelope {
    pub invite: InviteJson,
    /// An email with a link to the project is on its way to the invited address (the server is set up for email,
    /// and no sending limit was reached). Since version 4 (DECISIONS D99).
    pub emailed: bool,
}

#[derive(Debug, Deserialize)]
pub struct RegisterBody {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct InviteBody {
    pub email: String,
    /// The role joining gives: `manager` (the default) or `developer`. Since version 4.
    #[serde(default)]
    pub role: Option<String>,
    /// The inviter's app language (`en`, `vi`, `zh`, or a tag such as `vi-VN`) for the invitation email; English
    /// when absent or unknown. Since version 4 (DECISIONS D99).
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RoleBody {
    pub role: String,
}

// ---------------------------------------------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------------------------------------------

/// A project name: 1–100 characters after trimming, no NUL. Returns it trimmed.
pub fn valid_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    let chars = name.chars().count();
    if !(1..=MAX_NAME_CHARS).contains(&chars) {
        return Err(ApiError::field(
            "name",
            format!("name must be 1 to {MAX_NAME_CHARS} characters long."),
        ));
    }
    if name.contains('\0') {
        return Err(ApiError::field(
            "name",
            "name must not contain NUL characters.",
        ));
    }
    Ok(name.to_string())
}

/// An invited address, trimmed and lowercased: 3–254 characters with one `@` that is neither first nor last, and no
/// whitespace or control characters.
pub fn valid_invite_email(raw: &str) -> Result<String, ApiError> {
    let email = normalize_email(raw);
    let ok = EMAIL_CHARS.contains(&email.chars().count())
        && email.matches('@').count() == 1
        && !email.starts_with('@')
        && !email.ends_with('@')
        && !email.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok {
        Ok(email)
    } else {
        Err(ApiError::field(
            "email",
            "email must be an email address: 3 to 254 characters with one @, and no spaces.",
        ))
    }
}

/// The project a path names: a canonical UUID, else no such project.
fn project_in_path(id: &str) -> Result<Uuid, ApiError> {
    parse_workspace_id(id).ok_or(ApiError::Missing(PROJECT_NOT_FOUND))
}

// ---------------------------------------------------------------------------------------------------------------
// Membership (also used by the sync handlers)
// ---------------------------------------------------------------------------------------------------------------

/// Locks the project's row until the transaction ends (pushes to it and changes of its members are serialized);
/// `false` when there is no such project.
pub(crate) async fn lock_project(
    conn: &mut PgConnection,
    project_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query("SELECT 1 FROM projects WHERE id = $1 FOR NO KEY UPDATE")
            .bind(project_id)
            .fetch_optional(conn)
            .await?
            .is_some(),
    )
}

/// The caller's role in the project now, `None` when it is not a member (or there is no such project).
pub(crate) async fn role_of<'e, E>(
    executor: E,
    project_id: Uuid,
    user_id: Uuid,
) -> Result<Option<Role>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let role: Option<(String, bool)> = sqlx::query_as(
        "SELECT role, developer FROM project_members WHERE project_id = $1 AND user_id = $2",
    )
    .bind(project_id)
    .bind(user_id)
    .fetch_optional(executor)
    .await?;
    Ok(role.map(|(role, developer)| Role::from_db(&role, developer)))
}

/// For a push (or a change of the project): locks the project when the caller is a member, then reads the role again
/// (after the lock, so a removal that committed while this waited is seen). `None` when the caller may not write
/// there. A project the caller is not a member of is never locked: naming it cannot hold up its members.
pub(crate) async fn lock_for_push(
    conn: &mut PgConnection,
    project_id: Uuid,
    user_id: Uuid,
) -> Result<Option<Role>, sqlx::Error> {
    if role_of(&mut *conn, project_id, user_id).await?.is_none()
        || !lock_project(conn, project_id).await?
    {
        return Ok(None);
    }
    role_of(conn, project_id, user_id).await
}

/// The project's name follows its `workspaces` record (for invitations).
pub(crate) async fn follow_name(
    conn: &mut PgConnection,
    project_id: Uuid,
    name: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE projects SET name = $2 WHERE id = $1 AND name <> $2")
        .bind(project_id)
        .bind(name)
        .execute(conn)
        .await?;
    Ok(())
}

/// Locks the project and returns the caller's role: `404` when it is not a member.
async fn require_member(
    conn: &mut PgConnection,
    project_id: Uuid,
    user_id: Uuid,
) -> Result<Role, ApiError> {
    lock_for_push(conn, project_id, user_id)
        .await?
        .ok_or(ApiError::Missing(PROJECT_NOT_FOUND))
}

/// Like [`require_member`], and `403` for anyone but the owner.
async fn require_owner(
    conn: &mut PgConnection,
    project_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    match require_member(conn, project_id, user_id).await? {
        Role::Owner => Ok(()),
        Role::Manager | Role::Developer => Err(ApiError::Forbidden),
    }
}

/// Gives every `board_tasks`, `board_task_updates` and `board_field_values` record of the project a new sequence
/// number, so each member pulls them again: after a role change, a developer's next pull shows or hides them. The
/// project must be locked.
pub(crate) async fn resequence_tasks(
    conn: &mut PgConnection,
    project_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE project_records SET server_seq = nextval('records_server_seq') \
         WHERE project_id = $1 AND entity IN ('board_tasks', 'board_task_updates', 'board_field_values')",
    )
    .bind(project_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Stores a record the server writes itself (a project's `workspaces` record, a member's person) with the lowest
/// stamp ([`REGISTRATION_HLC`], device [`REGISTRATION_DEVICE`], version 0), so any change by a member wins over it.
/// The project must be locked (its sequence numbers become visible in order).
async fn store_server_record(
    conn: &mut PgConnection,
    project_id: Uuid,
    entity: &str,
    id: &str,
    data: Value,
) -> Result<(), sqlx::Error> {
    let record = Version {
        data: data.as_object().cloned(),
        fields: Default::default(),
        deleted: false,
        version: 0,
        hlc: REGISTRATION_HLC.to_string(),
        device_id: REGISTRATION_DEVICE.to_string(),
    }
    .complete();
    let fields = Value::Object(
        record
            .fields
            .iter()
            .map(|(k, s)| (k.clone(), Value::String(s.clone())))
            .collect(),
    );
    sqlx::query(
        "INSERT INTO project_records (project_id, entity, id, workspace_id, data, field_hlcs, field_hlcs_stamp, \
         version, hlc, deleted, device_id, server_seq, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, false, $10, nextval('records_server_seq'), $11)",
    )
    .bind(project_id)
    .bind(entity)
    .bind(id)
    .bind(project_id.to_string())
    .bind(record.data.clone().map(Value::Object))
    .bind(fields)
    .bind(stamp(REGISTRATION_HLC, REGISTRATION_DEVICE))
    .bind(record.version)
    .bind(&record.hlc)
    .bind(&record.device_id)
    .bind(chrono::Utc::now().timestamp_millis())
    .execute(conn)
    .await?;
    Ok(())
}

/// Stores the member's person ([`member_person_id`]) unless the project already has that record (also a deleted or
/// purged one: a person someone removed stays removed). Its name is the account's name, else its address; when a live
/// person of the project already has that name, "Name (address)", so names still tell people apart. Its `avatar` is
/// the account's ([`crate::avatar`]). The project must be locked.
pub(crate) async fn ensure_member_person(
    conn: &mut PgConnection,
    project_id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    let id = member_person_id(project_id, user_id).to_string();
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM project_records WHERE project_id = $1 AND entity = 'people' AND id = $2)",
    )
    .bind(project_id)
    .bind(&id)
    .fetch_one(&mut *conn)
    .await?;
    if exists {
        return Ok(());
    }
    let Some((name, email, avatar)): Option<(String, String, String)> = sqlx::query_as(
        "SELECT name, email, CASE WHEN custom_avatar <> '' THEN custom_avatar ELSE google_avatar END \
         FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(());
    };
    let base = match collapse(&name) {
        n if n.is_empty() => email.clone(),
        n => n,
    };
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM project_records WHERE project_id = $1 AND entity = 'people' \
         AND NOT deleted AND data IS NOT NULL AND lower(btrim(data->>'name')) = lower($2))",
    )
    .bind(project_id)
    .bind(&base)
    .fetch_one(&mut *conn)
    .await?;
    let name = if taken && base != email {
        format!("{base} ({email})")
    } else {
        base
    };
    let now = chrono::Utc::now().timestamp_millis();
    store_server_record(
        conn,
        project_id,
        PEOPLE,
        &id,
        json!({ "name": name, "avatar": avatar, "created_at": now, "updated_at": now }),
    )
    .await
}

// ---------------------------------------------------------------------------------------------------------------
// Project people: members only
// ---------------------------------------------------------------------------------------------------------------

/// The ids among `ids` of the project's live people (neither deleted nor purged).
async fn live_people(
    conn: &mut PgConnection,
    project_id: Uuid,
    ids: &[&str],
) -> Result<HashSet<String>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let live: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM project_records WHERE project_id = $1 AND entity = 'people' \
         AND NOT deleted AND data IS NOT NULL AND id = ANY($2)",
    )
    .bind(project_id)
    .bind(ids)
    .fetch_all(conn)
    .await?;
    Ok(live.into_iter().collect())
}

/// A task's `assignees` with only the ids in `live`, in their order: `None` when that is what it holds already. A
/// value that is not a list becomes the empty list.
pub fn kept_assignees(value: &Value, live: &HashSet<String>) -> Option<Value> {
    let Some(ids) = value.as_array() else {
        return Some(Value::Array(Vec::new()));
    };
    let kept: Vec<Value> = ids
        .iter()
        .filter(|id| id.as_str().is_some_and(|id| live.contains(id)))
        .cloned()
        .collect();
    (kept.len() != ids.len()).then_some(Value::Array(kept))
}

/// In a project, a task is assigned to the project's people only, which are its members' people (the server writes
/// them; a person a client pushes is refused): the merged version of a pushed task keeps in `assignees` only the ids of
/// the project's live people, and drops the rest with a server stamp ([`Version::server_set`]), so the client takes
/// the list. The project must be locked.
pub(crate) async fn keep_live_assignees(
    conn: &mut PgConnection,
    project_id: Uuid,
    result: &mut Version,
) -> Result<(), sqlx::Error> {
    let Some(value) = result.data.as_ref().and_then(|d| d.get(ASSIGNEES)) else {
        return Ok(());
    };
    let ids: Vec<&str> = value
        .as_array()
        .map(|ids| ids.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let live = live_people(conn, project_id, &ids).await?;
    if let Some(kept) = kept_assignees(value, &live) {
        result.server_set(ASSIGNEES, kept);
    }
    Ok(())
}

/// What [`remove_free_people`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FreePeopleRemoved {
    /// People deleted.
    pub people: u64,
    /// Tasks whose `assignees` lost them.
    pub tasks: u64,
}

/// The projects with a live person whose last change was not the server's (candidates: a member's person a client
/// changed, or a person a client created).
const PROJECTS_WITH_CLIENT_PEOPLE: &str = "\
SELECT DISTINCT project_id FROM project_records \
WHERE entity = 'people' AND NOT deleted AND data IS NOT NULL AND device_id <> 'server' ORDER BY project_id";

/// Deletes the people of every project that are not member people — the free-text people clients created by typing a
/// name, before projects assigned members only — and removes them from every task's `assignees` (run at start;
/// idempotent). A person is deleted the way a client would (`deleted`, the record stays: clients keep their task
/// assignees pointing at it) and each task keeps only the project's live people; every change carries a server stamp,
/// so it wins over what clients hold, and a new `server_seq`, so every member pulls it; a task whose assignees changed
/// re-numbers its updates and field values ([`resequence_children`]) for developers.
pub async fn remove_free_people(pool: &sqlx::PgPool) -> Result<FreePeopleRemoved, sqlx::Error> {
    let projects: Vec<Uuid> = sqlx::query_scalar(PROJECTS_WITH_CLIENT_PEOPLE)
        .fetch_all(pool)
        .await?;
    let mut removed = FreePeopleRemoved::default();
    // Every account's id, read once and only when a person may be the member person of someone who left.
    let mut all_users: Option<Vec<Uuid>> = None;
    for project_id in projects {
        let mut tx = pool.begin().await?;
        if !lock_project(&mut tx, project_id).await? {
            continue;
        }
        let stream = Stream::Project(project_id);
        let people: Vec<Stored> = load_entity(&mut tx, stream, PEOPLE)
            .await?
            .into_iter()
            .filter(|p| p.version.data.is_some() && !p.version.deleted)
            .collect();
        let members: Vec<Uuid> =
            sqlx::query_scalar("SELECT user_id FROM project_members WHERE project_id = $1")
                .bind(project_id)
                .fetch_all(&mut *tx)
                .await?;
        let mut member_people: HashSet<String> = members
            .iter()
            .map(|u| member_person_id(project_id, *u).to_string())
            .collect();
        // A member person is a UUID v5 of the project and an account: one that is not a current member's may be the
        // person of someone who left (it stays theirs).
        let former = |id: &str| {
            !member_people.contains(id)
                && Uuid::parse_str(id).is_ok_and(|u| u.get_version_num() == 5)
        };
        if people.iter().any(|p| former(&p.id)) {
            if all_users.is_none() {
                all_users = Some(
                    sqlx::query_scalar("SELECT id FROM users")
                        .fetch_all(pool)
                        .await?,
                );
            }
            member_people.extend(
                all_users
                    .iter()
                    .flatten()
                    .map(|u| member_person_id(project_id, *u).to_string()),
            );
        }
        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut live: HashSet<String> = HashSet::new();
        let mut deleted = 0;
        for person in people {
            if member_people.contains(&person.id) {
                live.insert(person.id);
                continue;
            }
            let mut version = person.version.clone();
            version.server_delete();
            store_version(
                &mut tx,
                stream,
                (&person.entity, &person.id, &person.workspace_id),
                &version,
                now_ms,
            )
            .await?;
            deleted += 1;
        }
        if deleted == 0 {
            tx.commit().await?;
            continue;
        }
        let mut tasks = 0;
        for task in load_entity(&mut tx, stream, BOARD_TASKS).await? {
            let Some(value) = task.version.data.as_ref().and_then(|d| d.get(ASSIGNEES)) else {
                continue;
            };
            let Some(kept) = kept_assignees(value, &live) else {
                continue;
            };
            let mut version = task.version.clone();
            version.server_set(ASSIGNEES, kept);
            store_version(
                &mut tx,
                stream,
                (&task.entity, &task.id, &task.workspace_id),
                &version,
                now_ms,
            )
            .await?;
            resequence_children(&mut tx, project_id, &task.id).await?;
            tasks += 1;
        }
        tx.commit().await?;
        removed.people += deleted;
        removed.tasks += tasks;
    }
    Ok(removed)
}

/// Spaces collapsed, trimmed (a name as people records keep it).
pub(crate) fn collapse(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Gives every member of every project its person (members who joined before version 4 have none): run at start.
/// Returns how many it stored.
pub async fn backfill_member_people(pool: &sqlx::PgPool) -> Result<u64, sqlx::Error> {
    let members: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT project_id, user_id FROM project_members ORDER BY project_id, user_id",
    )
    .fetch_all(pool)
    .await?;
    let mut stored = 0;
    for (project_id, user_id) in members {
        let id = member_person_id(project_id, user_id).to_string();
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM project_records WHERE project_id = $1 AND entity = 'people' AND id = $2)",
        )
        .bind(project_id)
        .bind(&id)
        .fetch_one(pool)
        .await?;
        if exists {
            continue;
        }
        let mut tx = pool.begin().await?;
        if lock_project(&mut tx, project_id).await? {
            ensure_member_person(&mut tx, project_id, user_id).await?;
            stored += 1;
        }
        tx.commit().await?;
    }
    Ok(stored)
}

/// The caller's current email address (trimmed and lowercased at sign-in).
async fn caller_email(conn: &mut PgConnection, user_id: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(conn)
        .await?
        .ok_or(ApiError::Unauthorized)
}

fn millis(t: DateTime<Utc>) -> i64 {
    t.timestamp_millis()
}

/// The projects `user_id` is a member of (only `only` when given), oldest first, as that member sees them in protocol
/// `version`.
async fn load_projects(
    conn: &mut PgConnection,
    user_id: Uuid,
    only: Option<Uuid>,
    version: u32,
) -> Result<Vec<ProjectJson>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT p.id, p.name, p.owner_id, p.created_at, m.role, m.developer \
         FROM projects p JOIN project_members m ON m.project_id = p.id AND m.user_id = $1 \
         WHERE $2::uuid IS NULL OR p.id = $2 \
         ORDER BY p.created_at, p.id",
    )
    .bind(user_id)
    .bind(only)
    .fetch_all(&mut *conn)
    .await?;
    let mut projects = Vec::with_capacity(rows.len());
    let mut index = HashMap::new();
    for row in &rows {
        let role: String = row.try_get("role")?;
        let project = ProjectJson {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            role: Role::from_db(&role, row.try_get("developer")?).wire(version),
            owner_id: row.try_get("owner_id")?,
            members: Vec::new(),
            invites: Vec::new(),
            created_at: millis(row.try_get("created_at")?),
        };
        index.insert(project.id, projects.len());
        projects.push(project);
    }
    if projects.is_empty() {
        return Ok(projects);
    }
    let ids: Vec<Uuid> = projects.iter().map(|p| p.id).collect();

    let members = sqlx::query(
        "SELECT m.project_id, m.user_id, u.name, u.email, m.role, m.developer, m.joined_at \
         FROM project_members m JOIN users u ON u.id = m.user_id \
         WHERE m.project_id = ANY($1) \
         ORDER BY m.project_id, (m.role = 'owner') DESC, m.joined_at, m.user_id",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    for row in &members {
        let project_id: Uuid = row.try_get("project_id")?;
        let role: String = row.try_get("role")?;
        if let Some(&i) = index.get(&project_id) {
            projects[i].members.push(MemberJson {
                user_id: row.try_get("user_id")?,
                name: row.try_get("name")?,
                email: row.try_get("email")?,
                role: Role::from_db(&role, row.try_get("developer")?).wire(version),
                joined_at: millis(row.try_get("joined_at")?),
            });
        }
    }

    let invites = sqlx::query(
        "SELECT project_id, email, invited_at, developer FROM project_invites \
         WHERE project_id = ANY($1) ORDER BY invited_at, email",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    for row in &invites {
        let project_id: Uuid = row.try_get("project_id")?;
        if let Some(&i) = index.get(&project_id) {
            projects[i].invites.push(InviteJson {
                email: row.try_get("email")?,
                invited_at: millis(row.try_get("invited_at")?),
                role: Role::from_db("editor", row.try_get("developer")?).wire(version),
            });
        }
    }
    Ok(projects)
}

async fn load_project(
    conn: &mut PgConnection,
    user_id: Uuid,
    project_id: Uuid,
    version: u32,
) -> Result<ProjectJson, ApiError> {
    load_projects(conn, user_id, Some(project_id), version)
        .await?
        .pop()
        .ok_or(ApiError::Missing(PROJECT_NOT_FOUND))
}

// ---------------------------------------------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------------------------------------------

/// Route layer: the project routes exist for version-3 requests only; an older client gets what it got before,
/// `404 not_found`.
pub async fn require_version(
    ClientProtocol(version): ClientProtocol,
    req: Request,
    next: Next,
) -> Response {
    if version < PROJECTS_SINCE {
        return ApiError::NotFound.into_response();
    }
    next.run(req).await
}

/// `GET /v1/projects` → `{"projects": [Project], "invitations": [Invitation]}`: the caller's projects (oldest
/// first) and the pending invitations to its email address for projects it is not a member of (oldest first).
pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
) -> Result<Json<ListResponse>, ApiError> {
    // One snapshot for every list.
    let mut tx = state.pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let email = caller_email(&mut tx, auth.user_id).await?;
    let projects = load_projects(&mut tx, auth.user_id, None, version).await?;
    let rows = sqlx::query(
        "SELECT i.project_id, p.name AS project_name, u.name AS by_name, u.email AS by_email, i.invited_at, \
         i.developer \
         FROM project_invites i \
         JOIN projects p ON p.id = i.project_id \
         JOIN users u ON u.id = i.invited_by \
         WHERE i.email = $2 \
           AND NOT EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = i.project_id AND m.user_id = $1) \
         ORDER BY i.invited_at, i.project_id",
    )
    .bind(auth.user_id)
    .bind(&email)
    .fetch_all(&mut *tx)
    .await?;
    let invitations = rows
        .iter()
        .map(|row| {
            Ok(InvitationJson {
                project_id: row.try_get("project_id")?,
                project_name: row.try_get("project_name")?,
                invited_by: InviterJson {
                    name: row.try_get("by_name")?,
                    email: row.try_get("by_email")?,
                },
                invited_at: millis(row.try_get("invited_at")?),
                role: Role::from_db("editor", row.try_get("developer")?).wire(version),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    tx.commit().await?;
    Ok(Json(ListResponse {
        projects,
        invitations,
    }))
}

/// `POST /v1/projects {id, name}` → `201 {"project"}`; `200` with the same body when the caller already owns that
/// id (the name is left as it is); `409` when the id is another account's project or an account's workspace id;
/// `400` for a bad id or name, or when the caller already owns [`MAX_OWNED_PROJECTS`].
///
/// Stores the project's `workspaces` record `{name, created_at, updated_at}` with the lowest stamp
/// ([`REGISTRATION_HLC`], device [`REGISTRATION_DEVICE`], version 0), so every pull of the project starts with its
/// name and any change by the owner wins over it.
pub async fn register(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
    ApiJson(body): ApiJson<RegisterBody>,
) -> Result<(StatusCode, Json<ProjectEnvelope>), ApiError> {
    let project_id = parse_workspace_id(&body.id)
        .ok_or_else(|| ApiError::field("id", "id must be a UUID in lowercase with hyphens."))?;
    let name = valid_name(&body.name)?;

    let mut tx = state.pool.begin().await?;
    // Serializes this account's registrations (the count of the projects it owns).
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(auth.user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::Unauthorized)?;

    if let Some(owner) = owner_of(&mut tx, project_id).await? {
        return already_registered(&mut tx, owner, auth.user_id, project_id, version).await;
    }
    let workspace_taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE workspace_id = $1)")
            .bind(project_id)
            .fetch_one(&mut *tx)
            .await?;
    if workspace_taken {
        return Err(ApiError::Conflict(ID_IN_USE));
    }
    let owned: i64 = sqlx::query_scalar("SELECT count(*) FROM projects WHERE owner_id = $1")
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await?;
    if owned >= MAX_OWNED_PROJECTS {
        return Err(ApiError::field(
            "projects",
            format!("An account can own at most {MAX_OWNED_PROJECTS} projects. Delete one to create another."),
        ));
    }

    let created_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "INSERT INTO projects (id, owner_id, name) VALUES ($1, $2, $3) \
         ON CONFLICT (id) DO NOTHING RETURNING created_at",
    )
    .bind(project_id)
    .bind(auth.user_id)
    .bind(&name)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(created_at) = created_at else {
        // Another account registered it meanwhile (this account's registrations are serialized).
        let owner = owner_of(&mut tx, project_id)
            .await?
            .ok_or_else(|| ApiError::internal("a conflicting project vanished"))?;
        return already_registered(&mut tx, owner, auth.user_id, project_id, version).await;
    };
    sqlx::query(
        "INSERT INTO project_members (project_id, user_id, role, joined_at) VALUES ($1, $2, 'owner', $3)",
    )
    .bind(project_id)
    .bind(auth.user_id)
    .bind(created_at)
    .execute(&mut *tx)
    .await?;

    let created_ms = millis(created_at);
    // No lock needed: nobody reaches the project before this registration commits.
    store_server_record(
        &mut tx,
        project_id,
        WORKSPACES,
        &project_id.to_string(),
        json!({ "name": name, "created_at": created_ms, "updated_at": created_ms }),
    )
    .await?;
    ensure_member_person(&mut tx, project_id, auth.user_id).await?;

    let project = load_project(&mut tx, auth.user_id, project_id, version).await?;
    tx.commit().await?;
    tracing::info!(%project_id, owner = %auth.user_id, "project registered");
    Ok((StatusCode::CREATED, Json(ProjectEnvelope { project })))
}

async fn owner_of(conn: &mut PgConnection, project_id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT owner_id FROM projects WHERE id = $1")
        .bind(project_id)
        .fetch_optional(conn)
        .await
}

/// The id is registered already: `200` when the caller owns it, else `409`.
async fn already_registered(
    conn: &mut PgConnection,
    owner: Uuid,
    caller: Uuid,
    project_id: Uuid,
    version: u32,
) -> Result<(StatusCode, Json<ProjectEnvelope>), ApiError> {
    if owner != caller {
        return Err(ApiError::Conflict(ID_IN_USE));
    }
    let project = load_project(conn, caller, project_id, version).await?;
    Ok((StatusCode::OK, Json(ProjectEnvelope { project })))
}

/// `DELETE /v1/projects/{id}` (owner) → `204`: the project with its members, invitations and records, for everyone.
pub async fn delete(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiPath(id): ApiPath<String>,
) -> Result<StatusCode, ApiError> {
    let project_id = project_in_path(&id)?;
    let mut tx = state.pool.begin().await?;
    require_owner(&mut tx, project_id, auth.user_id).await?;
    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(project_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(%project_id, "project deleted");
    Ok(StatusCode::NO_CONTENT)
}

/// The invitation email to `email` for `project_id`, from `inviter`: `None` when the server sends no email.
async fn invitation_email(
    state: &AppState,
    conn: &mut PgConnection,
    inviter: Uuid,
    project_id: Uuid,
    email: &str,
    role: Role,
    locale: Option<&str>,
) -> Result<Option<Email>, ApiError> {
    if state.mailer.is_none() {
        return Ok(None);
    }
    let row = sqlx::query(
        "SELECT p.name AS project_name, u.name AS by_name, u.email AS by_email \
         FROM projects p JOIN users u ON u.id = $2 WHERE p.id = $1",
    )
    .bind(project_id)
    .bind(inviter)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let project_name: String = row.try_get("project_name")?;
    let inviter_name: String = row.try_get("by_name")?;
    let inviter_email: String = row.try_get("by_email")?;
    let invitation = Invitation {
        project_id,
        project_name: &project_name,
        inviter_name: &inviter_name,
        inviter_email: &inviter_email,
        invitee: email,
        developer: role.is_developer(),
        locale: Locale::from_tag(locale),
    };
    Ok(Some(invitation.render(&state.config.public_url)))
}

/// Sends `email` (once the invitation is committed): whether it is on its way.
fn send_invitation(
    state: &AppState,
    inviter: Uuid,
    project_id: Uuid,
    email: Option<Email>,
) -> bool {
    match (&state.mailer, email) {
        (Some(mailer), Some(email)) => mailer.queue_invitation(inviter, project_id, email),
        _ => false,
    }
}

/// `POST /v1/projects/{id}/invites {email, role?, locale?}` (owner) → `201 {"invite", "emailed"}`; `200` with the
/// existing invite (given the role named, if any; its email is sent again); `409` when a member has that address;
/// `400` for a bad address or role, or a project with [`MAX_MEMBERS_AND_INVITES`] already. With SMTP set up, the
/// address gets an email with a link to the project ([`crate::mail`]); `emailed` says whether one is on its way.
pub async fn invite(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<InviteBody>,
) -> Result<(StatusCode, Json<InviteEnvelope>), ApiError> {
    let project_id = project_in_path(&id)?;
    let mut tx = state.pool.begin().await?;
    require_owner(&mut tx, project_id, auth.user_id).await?;
    let email = valid_invite_email(&body.email)?;
    let role = body.role.as_deref().map(Role::given).transpose()?;
    let locale = body.locale.as_deref();

    let existing: Option<(DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT invited_at, developer FROM project_invites WHERE project_id = $1 AND email = $2",
    )
    .bind(project_id)
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((invited_at, developer)) = existing {
        let role = role.unwrap_or(Role::from_db("editor", developer));
        if role.is_developer() != developer {
            sqlx::query(
                "UPDATE project_invites SET developer = $3 WHERE project_id = $1 AND email = $2",
            )
            .bind(project_id)
            .bind(&email)
            .bind(role.is_developer())
            .execute(&mut *tx)
            .await?;
        }
        let message = invitation_email(
            &state,
            &mut tx,
            auth.user_id,
            project_id,
            &email,
            role,
            locale,
        )
        .await?;
        tx.commit().await?;
        let emailed = send_invitation(&state, auth.user_id, project_id, message);
        let invite = InviteJson {
            email,
            invited_at: millis(invited_at),
            role: role.wire(version),
        };
        return Ok((StatusCode::OK, Json(InviteEnvelope { invite, emailed })));
    }
    let role = role.unwrap_or(Role::Manager);
    let member: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM project_members m JOIN users u ON u.id = m.user_id \
         WHERE m.project_id = $1 AND u.email = $2)",
    )
    .bind(project_id)
    .bind(&email)
    .fetch_one(&mut *tx)
    .await?;
    if member {
        return Err(ApiError::Conflict(ALREADY_MEMBER));
    }
    let people: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM project_members WHERE project_id = $1) \
              + (SELECT count(*) FROM project_invites WHERE project_id = $1)",
    )
    .bind(project_id)
    .fetch_one(&mut *tx)
    .await?;
    if people >= MAX_MEMBERS_AND_INVITES {
        return Err(ApiError::field(
            "invites",
            format!(
                "A project has at most {MAX_MEMBERS_AND_INVITES} members and pending invitations together. \
                 Cancel an invitation or remove a member first."
            ),
        ));
    }
    let invited_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO project_invites (project_id, email, invited_by, developer) VALUES ($1, $2, $3, $4) \
         RETURNING invited_at",
    )
    .bind(project_id)
    .bind(&email)
    .bind(auth.user_id)
    .bind(role.is_developer())
    .fetch_one(&mut *tx)
    .await?;
    let message = invitation_email(
        &state,
        &mut tx,
        auth.user_id,
        project_id,
        &email,
        role,
        locale,
    )
    .await?;
    tx.commit().await?;
    let emailed = send_invitation(&state, auth.user_id, project_id, message);
    let invite = InviteJson {
        email,
        invited_at: millis(invited_at),
        role: role.wire(version),
    };
    Ok((
        StatusCode::CREATED,
        Json(InviteEnvelope { invite, emailed }),
    ))
}

/// `DELETE /v1/projects/{id}/invites/{email}` (owner) → `204`, also when there was no such invitation.
pub async fn cancel_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiPath((id, email)): ApiPath<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let project_id = project_in_path(&id)?;
    let mut tx = state.pool.begin().await?;
    require_owner(&mut tx, project_id, auth.user_id).await?;
    sqlx::query("DELETE FROM project_invites WHERE project_id = $1 AND email = $2")
        .bind(project_id)
        .bind(normalize_email(&email))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/projects/{id}/join` (invited account) → `200 {"project"}`: joins with the invitation's role (and gets
/// its member person) and removes the invitation; `200` when already a member; `404` when no invitation for the
/// caller's email is pending.
pub async fn join(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<ProjectEnvelope>, ApiError> {
    let project_id = parse_workspace_id(&id).ok_or(ApiError::Missing(NO_INVITATION))?;
    let mut tx = state.pool.begin().await?;
    let email = caller_email(&mut tx, auth.user_id).await?;
    // Only a member or an invited account gets as far as the project's lock.
    let may_join: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM project_members WHERE project_id = $1 AND user_id = $2) \
             OR EXISTS (SELECT 1 FROM project_invites WHERE project_id = $1 AND email = $3)",
    )
    .bind(project_id)
    .bind(auth.user_id)
    .bind(&email)
    .fetch_one(&mut *tx)
    .await?;
    if !may_join || !lock_project(&mut tx, project_id).await? {
        return Err(ApiError::Missing(NO_INVITATION));
    }
    let invited: Option<bool> = sqlx::query_scalar(
        "DELETE FROM project_invites WHERE project_id = $1 AND email = $2 RETURNING developer",
    )
    .bind(project_id)
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await?;
    match (role_of(&mut *tx, project_id, auth.user_id).await?, invited) {
        (Some(_), _) => {}
        (None, Some(developer)) => {
            sqlx::query(
                "INSERT INTO project_members (project_id, user_id, role, developer) VALUES ($1, $2, 'editor', $3)",
            )
            .bind(project_id)
            .bind(auth.user_id)
            .bind(developer)
            .execute(&mut *tx)
            .await?;
            ensure_member_person(&mut tx, project_id, auth.user_id).await?;
            tracing::info!(%project_id, user_id = %auth.user_id, developer, "joined a project");
        }
        (None, None) => return Err(ApiError::Missing(NO_INVITATION)),
    }
    let project = load_project(&mut tx, auth.user_id, project_id, version).await?;
    tx.commit().await?;
    Ok(Json(ProjectEnvelope { project }))
}

/// `POST /v1/projects/{id}/decline` (invited account) → `204`; removes the invitation for the caller's email (also
/// when there was none).
pub async fn decline(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiPath(id): ApiPath<String>,
) -> Result<StatusCode, ApiError> {
    if let Some(project_id) = parse_workspace_id(&id) {
        let mut conn = state.pool.acquire().await?;
        let email = caller_email(&mut conn, auth.user_id).await?;
        sqlx::query("DELETE FROM project_invites WHERE project_id = $1 AND email = $2")
            .bind(project_id)
            .bind(&email)
            .execute(&mut *conn)
            .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /v1/projects/{id}/members/{user_id}` → `204`: the owner removes a member, or a member leaves. `400`
/// when the owner names itself (it deletes the project instead), `404` when that user is not a member, `403` when a
/// member names someone else. The member's person stays (its assignments with it). A member the owner removes gets a
/// `removed_from_project` event ([`notifications`]); leaving records none.
pub async fn remove_member(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiPath((id, user)): ApiPath<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let project_id = project_in_path(&id)?;
    let target = Uuid::parse_str(&user).ok();
    let mut tx = state.pool.begin().await?;
    match require_member(&mut tx, project_id, auth.user_id).await? {
        Role::Owner => {
            if target == Some(auth.user_id) {
                return Err(ApiError::field(
                    "user_id",
                    "The owner cannot leave the project. Delete the project instead.",
                ));
            }
            let target = target.ok_or(ApiError::Missing(NOT_A_MEMBER))?;
            let removed = sqlx::query(
                "DELETE FROM project_members WHERE project_id = $1 AND user_id = $2 AND role = 'editor'",
            )
            .bind(project_id)
            .bind(target)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if removed == 0 {
                return Err(ApiError::Missing(NOT_A_MEMBER));
            }
            let event = Event {
                user_id: target,
                project_id,
                what: What::RemovedFromProject,
            };
            notifications::record(&mut tx, auth.user_id, &[event]).await?;
        }
        Role::Manager | Role::Developer => {
            if target != Some(auth.user_id) {
                return Err(ApiError::Forbidden);
            }
            sqlx::query("DELETE FROM project_members WHERE project_id = $1 AND user_id = $2")
                .bind(project_id)
                .bind(auth.user_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    tracing::info!(%project_id, "member removed");
    Ok(StatusCode::NO_CONTENT)
}

/// `PATCH /v1/projects/{id}/members/{user_id} {role}` (owner, version 4) → `200 {"project"}`: makes a member a
/// `manager` or a `developer`. When the role changes, every task record of the project gets a new sequence number
/// ([`resequence_tasks`]), so the member's next pull shows or hides them, and the member gets a `role_changed` event
/// ([`notifications`]). `400` for the owner itself or a bad role, `404` when that user is not a member (or the request
/// is version 3, which has no such route).
pub async fn set_role(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
    ApiPath((id, user)): ApiPath<(String, String)>,
    ApiJson(body): ApiJson<RoleBody>,
) -> Result<Json<ProjectEnvelope>, ApiError> {
    if version < ROLES_SINCE {
        return Err(ApiError::NotFound);
    }
    let project_id = project_in_path(&id)?;
    let role = Role::given(&body.role)?;
    let target = Uuid::parse_str(&user).ok();
    let mut tx = state.pool.begin().await?;
    require_owner(&mut tx, project_id, auth.user_id).await?;
    let target = target.ok_or(ApiError::Missing(NOT_A_MEMBER))?;
    if target == auth.user_id {
        return Err(ApiError::field("user_id", OWNER_ROLE));
    }
    let changed = sqlx::query(
        "UPDATE project_members SET developer = $3 \
         WHERE project_id = $1 AND user_id = $2 AND role = 'editor' AND developer <> $3",
    )
    .bind(project_id)
    .bind(target)
    .bind(role.is_developer())
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    let mut events = Vec::new();
    if changed {
        resequence_tasks(&mut tx, project_id).await?;
        events.push(Event {
            user_id: target,
            project_id,
            what: What::RoleChanged(role),
        });
        tracing::info!(%project_id, user_id = %target, developer = role.is_developer(), "role changed");
    } else if role_of(&mut *tx, project_id, target).await?.is_none() {
        return Err(ApiError::Missing(NOT_A_MEMBER));
    }
    let project = load_project(&mut tx, auth.user_id, project_id, version).await?;
    notifications::record(&mut tx, auth.user_id, &events).await?;
    tx.commit().await?;
    Ok(Json(ProjectEnvelope { project }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field_of(err: ApiError) -> String {
        match err {
            ApiError::Validation(fields) => fields.keys().next().cloned().unwrap_or_default(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn names() {
        assert_eq!(valid_name("  Website ").unwrap(), "Website");
        assert_eq!(valid_name(&"é".repeat(100)).unwrap(), "é".repeat(100));
        assert_eq!(
            valid_name(&format!(" {} ", "x".repeat(100))).unwrap().len(),
            100
        );
        for bad in ["", "   ", "\t\n", &"x".repeat(101), "a\u{0}b"] {
            assert_eq!(field_of(valid_name(bad).unwrap_err()), "name", "{bad:?}");
        }
    }

    #[test]
    fn invite_emails() {
        assert_eq!(
            valid_invite_email("  Bo@Example.COM ").unwrap(),
            "bo@example.com"
        );
        assert_eq!(valid_invite_email("a@b").unwrap(), "a@b");
        let long = format!("{}@example.com", "x".repeat(254 - 12));
        assert_eq!(long.chars().count(), 254);
        assert!(valid_invite_email(&long).is_ok());
        for bad in [
            "",
            "ab",
            "@b",
            "a@",
            "ab",
            "a@b@c",
            "a b@c",
            "a@b\u{7}",
            "a\u{a0}@b",
            &format!("{}@example.com", "x".repeat(254 - 11)),
        ] {
            assert_eq!(
                field_of(valid_invite_email(bad).unwrap_err()),
                "email",
                "{bad:?}"
            );
        }
    }

    #[test]
    fn roles_on_the_wire() {
        assert_eq!(Role::from_db("owner", false), Role::Owner);
        assert_eq!(Role::from_db("owner", true), Role::Owner);
        assert_eq!(Role::from_db("editor", false), Role::Manager);
        assert_eq!(Role::from_db("editor", true), Role::Developer);
        for (role, v3, v4) in [
            (Role::Owner, "owner", "owner"),
            (Role::Manager, "editor", "manager"),
            (Role::Developer, "editor", "developer"),
        ] {
            assert_eq!((role.wire(3), role.wire(4)), (v3, v4));
        }
        assert_eq!(Role::given(" Developer ").unwrap(), Role::Developer);
        assert_eq!(Role::given("editor").unwrap(), Role::Manager);
        assert_eq!(Role::given("manager").unwrap(), Role::Manager);
        for bad in ["", "owner", "admin"] {
            assert_eq!(field_of(Role::given(bad).unwrap_err()), "role", "{bad:?}");
        }
    }

    #[test]
    fn member_people_have_fixed_ids() {
        let project = Uuid::parse_str("0190a5d0-0000-4000-8000-0000000000aa").unwrap();
        let user = Uuid::parse_str("0190a5d0-0000-4000-8000-000000000001").unwrap();
        let id = member_person_id(project, user);
        assert_eq!(id, member_person_id(project, user));
        assert_eq!(id.get_version_num(), 5);
        assert_ne!(id, member_person_id(user, project));
        assert_eq!(collapse("  Ada \t Lovelace "), "Ada Lovelace");
    }

    #[test]
    fn assignees_keep_live_people_only() {
        let live: HashSet<String> = ["m1", "m2"].iter().map(|s| s.to_string()).collect();
        // Nothing to drop: unchanged (also empty).
        assert_eq!(kept_assignees(&json!(["m2", "m1"]), &live), None);
        assert_eq!(kept_assignees(&json!([]), &live), None);
        // Free-text people, unknown ids and non-strings go; the order of the rest stays.
        assert_eq!(
            kept_assignees(&json!(["free", "m2", 5, "m1", "gone"]), &live),
            Some(json!(["m2", "m1"]))
        );
        assert_eq!(kept_assignees(&json!(["free"]), &live), Some(json!([])));
        // Not a list: the empty list.
        assert_eq!(kept_assignees(&json!(null), &live), Some(json!([])));
        assert_eq!(kept_assignees(&json!("m1"), &live), Some(json!([])));
    }
}
