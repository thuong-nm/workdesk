//! `GET /v1/notifications` (protocol version 5) — events about what someone else did that concerns the caller
//! (docs/sync-protocol.md → Notifications):
//!
//! | `kind` | for | recorded when |
//! |---|---|---|
//! | `task_assigned` | each member whose member person a project task's `assignees` gain | a push stores the task ([`crate::sync::push`]) |
//! | `role_changed` | the member | the owner changes its role ([`crate::projects::set_role`]) |
//! | `removed_from_project` | the member | the owner removes it ([`crate::projects::remove_member`]) |
//!
//! Nothing is recorded for what an account does to itself (assigning itself, leaving a project). An event is recorded
//! in the transaction of its change, so it exists exactly when the change was stored, and it keeps what it shows
//! (`data`: the project's name, the actor's name, the task's title) as it was then. Events are kept
//! [`RETENTION_DAYS`] days ([`crate::purge_expired`]). The server keeps no read state: a client pages by `seq` and
//! remembers what it has shown.
//!
//! A transaction inserts its events last, just before it commits, under one transaction-level advisory lock
//! ([`record`]): it draws their `seq`s only once every earlier transaction that inserted events has committed, so
//! events become visible in `seq` order and a client that follows `seq` never skips one (what the project locks do for
//! pulls). The lock comes after the transaction's project and user locks, so it adds no lock-order cycle.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap};

use axum::extract::State;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::error::ApiError;
use crate::extract::{ApiQuery, AuthUser};
use crate::merge::Version;
use crate::projects::{self, Role};
use crate::protocol::ROLES_SINCE;
use crate::state::AppState;

/// Days an event is kept: older ones are no longer listed, and [`crate::purge_expired`] deletes them.
pub const RETENTION_DAYS: i32 = 30;
/// Default and maximum page size of `GET /v1/notifications`.
pub const MAX_LIST_LIMIT: i64 = 200;

/// `kind`: a project task's `assignees` gained the account's member person.
pub const TASK_ASSIGNED: &str = "task_assigned";
/// `kind`: the owner changed the account's role in a project.
pub const ROLE_CHANGED: &str = "role_changed";
/// `kind`: the owner removed the account from a project.
pub const REMOVED_FROM_PROJECT: &str = "removed_from_project";

/// The key of the transaction-level advisory lock under which events are inserted ("WDNOTIFY").
const RECORD_LOCK: i64 = 0x5744_4e4f_5449_4659;

// ---------------------------------------------------------------------------------------------------------------
// Wire objects
// ---------------------------------------------------------------------------------------------------------------

/// `Notification`. A field its kind does not use is `null`.
#[derive(Debug, Serialize)]
pub struct NotificationJson {
    pub seq: i64,
    pub kind: String,
    pub project_id: Option<Uuid>,
    /// The project's name when the event was recorded.
    pub project_name: Option<String>,
    /// `task_assigned`.
    pub task_id: Option<String>,
    /// `task_assigned`: the task's title when it was assigned.
    pub task_title: Option<String>,
    /// `role_changed`: the new role (`owner` | `manager` | `developer`).
    pub role: Option<String>,
    /// Who did it: that account's name, else its email address.
    pub actor_name: Option<String>,
    pub created_at: i64,
}

impl NotificationJson {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(NotificationJson {
            seq: row.try_get("seq")?,
            kind: row.try_get("kind")?,
            project_id: row.try_get("project_id")?,
            project_name: row.try_get("project_name")?,
            task_id: row.try_get("task_id")?,
            task_title: row.try_get("task_title")?,
            role: row.try_get("role")?,
            actor_name: row.try_get("actor_name")?,
            created_at: row
                .try_get::<DateTime<Utc>, _>("created_at")?
                .timestamp_millis(),
        })
    }
}

#[derive(Debug, Serialize)]
pub struct NotificationsResponse {
    pub notifications: Vec<NotificationJson>,
    pub has_more: bool,
}

// ---------------------------------------------------------------------------------------------------------------
// Recording
// ---------------------------------------------------------------------------------------------------------------

/// An event to record for the account `user_id`, about the project `project_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Event {
    pub user_id: Uuid,
    pub project_id: Uuid,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum What {
    /// The task's `assignees` gained the account's member person.
    TaskAssigned { task_id: String, task_title: String },
    /// The account's role is now this one.
    RoleChanged(Role),
    /// The account is no longer a member.
    RemovedFromProject,
}

impl Event {
    fn kind(&self) -> &'static str {
        match self.what {
            What::TaskAssigned { .. } => TASK_ASSIGNED,
            What::RoleChanged(_) => ROLE_CHANGED,
            What::RemovedFromProject => REMOVED_FROM_PROJECT,
        }
    }

    /// The stored `data`: what the event shows besides its kind and project id.
    fn data(&self, project_name: &str, actor_name: &str) -> Value {
        let mut data = json!({ "project_name": project_name, "actor_name": actor_name });
        match &self.what {
            What::TaskAssigned {
                task_id,
                task_title,
            } => {
                data["task_id"] = json!(task_id);
                data["task_title"] = json!(task_title);
            }
            // The role names of version 4 and later.
            What::RoleChanged(role) => data["role"] = json!(role.wire(ROLES_SINCE)),
            What::RemovedFromProject => {}
        }
        data
    }
}

/// The `task_assigned` events of one push. Each project's members are loaded once, when one of its tasks first gains
/// an assignee.
#[derive(Debug, Default)]
pub(crate) struct Assignments {
    /// Per project: its members by the id of their member person ([`projects::member_person_id`]).
    members: HashMap<Uuid, HashMap<String, Uuid>>,
    pub events: Vec<Event>,
}

impl Assignments {
    /// After a push of `actor` stored the task `task_id` of `project_id` as `after` (over `before`, `None` for a new
    /// task): a `task_assigned` event for each member whose member person is in its `assignees` now and was not
    /// before, except `actor`. A deleted task (in the trash) gives none. The project must be locked.
    pub async fn task_stored(
        &mut self,
        conn: &mut PgConnection,
        project_id: Uuid,
        actor: Uuid,
        task_id: &str,
        before: Option<&Version>,
        after: &Version,
    ) -> Result<(), sqlx::Error> {
        if after.deleted {
            return Ok(());
        }
        let added = added_assignees(before.and_then(|v| v.data.as_ref()), after.data.as_ref());
        if added.is_empty() {
            return Ok(());
        }
        let members = match self.members.entry(project_id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(members_by_person(conn, project_id).await?),
        };
        let task_title = after
            .data
            .as_ref()
            .and_then(|d| d.get("title"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        for person in added {
            match members.get(person) {
                Some(&user_id) if user_id != actor => self.events.push(Event {
                    user_id,
                    project_id,
                    what: What::TaskAssigned {
                        task_id: task_id.to_string(),
                        task_title: task_title.to_string(),
                    },
                }),
                _ => {}
            }
        }
        Ok(())
    }
}

/// The ids of a task's `assignees` (strings only).
fn assignees<'a>(data: Option<&'a Map<String, Value>>) -> impl Iterator<Item = &'a str> + 'a {
    data.and_then(|d| d.get("assignees"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// The ids in `after`'s `assignees` that `before`'s do not hold, in order and once each.
fn added_assignees<'a>(
    before: Option<&Map<String, Value>>,
    after: Option<&'a Map<String, Value>>,
) -> Vec<&'a str> {
    let had: BTreeSet<&str> = assignees(before).collect();
    let mut added: Vec<&str> = Vec::new();
    for id in assignees(after) {
        if !had.contains(id) && !added.contains(&id) {
            added.push(id);
        }
    }
    added
}

/// The members of `project_id` by the id of their member person.
async fn members_by_person(
    conn: &mut PgConnection,
    project_id: Uuid,
) -> Result<HashMap<String, Uuid>, sqlx::Error> {
    let users: Vec<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM project_members WHERE project_id = $1")
            .bind(project_id)
            .fetch_all(conn)
            .await?;
    Ok(users
        .into_iter()
        .map(|user_id| {
            let person = projects::member_person_id(project_id, user_id).to_string();
            (person, user_id)
        })
        .collect())
}

/// Records `events`, the doing of `actor`, in the caller's transaction. Call it last, right before the commit: it
/// takes the advisory lock that keeps events visible in `seq` order (see the module documentation), held until the
/// transaction ends. Each event shows its project's name now and the actor's name, else its email address.
pub(crate) async fn record(
    conn: &mut PgConnection,
    actor: Uuid,
    events: &[Event],
) -> Result<(), sqlx::Error> {
    if events.is_empty() {
        return Ok(());
    }
    let actor_name =
        match sqlx::query_as::<_, (String, String)>("SELECT name, email FROM users WHERE id = $1")
            .bind(actor)
            .fetch_optional(&mut *conn)
            .await?
        {
            Some((name, email)) => match projects::collapse(&name) {
                name if name.is_empty() => email,
                name => name,
            },
            None => String::new(),
        };
    let ids: Vec<Uuid> = events
        .iter()
        .map(|e| e.project_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names: HashMap<Uuid, String> =
        sqlx::query_as::<_, (Uuid, String)>("SELECT id, name FROM projects WHERE id = ANY($1)")
            .bind(&ids)
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .collect();

    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(RECORD_LOCK)
        .execute(&mut *conn)
        .await?;
    for event in events {
        let project_name = names.get(&event.project_id).map_or("", String::as_str);
        sqlx::query(
            "INSERT INTO notifications (user_id, kind, project_id, data) VALUES ($1, $2, $3, $4)",
        )
        .bind(event.user_id)
        .bind(event.kind())
        .bind(event.project_id)
        .bind(event.data(project_name, &actor_name))
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Handler
// ---------------------------------------------------------------------------------------------------------------

/// `?after` (default 0, integer ≥ 0) and `?limit` (default and maximum [`MAX_LIST_LIMIT`], at least 1).
fn list_params(params: &HashMap<String, String>) -> Result<(i64, i64), ApiError> {
    let after = match params.get("after") {
        None => 0,
        Some(v) => v
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= 0)
            .ok_or_else(|| ApiError::field("after", "after must be an integer ≥ 0."))?,
    };
    let limit = match params.get("limit") {
        None => MAX_LIST_LIMIT,
        Some(v) => v
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| (1..=MAX_LIST_LIMIT).contains(n))
            .ok_or_else(|| {
                ApiError::field(
                    "limit",
                    format!("limit must be an integer from 1 to {MAX_LIST_LIMIT}."),
                )
            })?,
    };
    Ok((after, limit))
}

/// A page: up to `$3` events (`limit + 1`, to know whether more follow) of the account `$1` after `$2`, from the last
/// `$4` days.
const LIST_PAGE: &str = "\
SELECT seq, kind, project_id, data->>'project_name' AS project_name, data->>'task_id' AS task_id,
       data->>'task_title' AS task_title, data->>'role' AS role, data->>'actor_name' AS actor_name, created_at
FROM notifications
WHERE user_id = $1 AND seq > $2 AND created_at > now() - make_interval(days => $4)
ORDER BY seq ASC LIMIT $3";

/// `GET /v1/notifications?after=<seq>&limit=<n>` → `{"notifications": [Notification], "has_more"}`: the caller's
/// events with `seq > after` from the last [`RETENTION_DAYS`] days, ascending. Clients ignore kinds they do not know.
pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiQuery(params): ApiQuery<HashMap<String, String>>,
) -> Result<Json<NotificationsResponse>, ApiError> {
    let (after, limit) = list_params(&params)?;
    let rows = sqlx::query(LIST_PAGE)
        .bind(auth.user_id)
        .bind(after)
        .bind(limit + 1)
        .bind(RETENTION_DAYS)
        .fetch_all(&state.pool)
        .await?;
    let has_more = rows.len() as i64 > limit;
    let notifications = rows
        .iter()
        .take(limit as usize)
        .map(NotificationJson::from_row)
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    Ok(Json(NotificationsResponse {
        notifications,
        has_more,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(assignees: Value) -> Map<String, Value> {
        json!({ "title": "x", "assignees": assignees })
            .as_object()
            .cloned()
            .unwrap()
    }

    #[test]
    fn added_assignees_are_the_new_ones_once() {
        let before = task(json!(["a", "b"]));
        let after = task(json!(["b", "c", "a", "c", 7, "d"]));
        assert_eq!(added_assignees(Some(&before), Some(&after)), ["c", "d"]);
        assert_eq!(added_assignees(None, Some(&before)), ["a", "b"]);
        assert!(added_assignees(Some(&after), Some(&before)).is_empty());
        assert!(added_assignees(Some(&before), None).is_empty());
        let no_list = json!({ "title": "x" }).as_object().cloned().unwrap();
        assert_eq!(added_assignees(Some(&no_list), Some(&before)), ["a", "b"]);
    }

    #[test]
    fn data_holds_what_the_kind_shows() {
        let user_id = Uuid::nil();
        let project_id = Uuid::nil();
        let assigned = Event {
            user_id,
            project_id,
            what: What::TaskAssigned {
                task_id: "t1".into(),
                task_title: "Fix login".into(),
            },
        };
        assert_eq!(assigned.kind(), "task_assigned");
        assert_eq!(
            assigned.data("Web", "An"),
            json!({ "project_name": "Web", "actor_name": "An", "task_id": "t1", "task_title": "Fix login" })
        );
        let role = Event {
            user_id,
            project_id,
            what: What::RoleChanged(Role::Manager),
        };
        assert_eq!(role.kind(), "role_changed");
        assert_eq!(role.data("Web", "An")["role"], "manager");
        let removed = Event {
            user_id,
            project_id,
            what: What::RemovedFromProject,
        };
        assert_eq!(removed.kind(), "removed_from_project");
        assert_eq!(
            removed.data("Web", "An"),
            json!({ "project_name": "Web", "actor_name": "An" })
        );
    }
}
