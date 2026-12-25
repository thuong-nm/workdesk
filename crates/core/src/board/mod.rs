//! The Board module: a kanban board of columns and tasks.
//!
//! Functions take a "reference" string wherever a column, type, person or task is named: an id, or a name
//! (case-insensitive; for tasks, an exact title). The UI passes ids; Claude (MCP) can pass names.
//!
//! Every function works on one board: its `project` argument is a project's id or case-insensitive name (the
//! personal workspace included, e.g. "Personal"), or `None` for the current project (see [`crate::projects`]).

mod auto_trash;
mod columns;
pub(crate) mod dates;
mod due;
mod fields;
mod people;
mod tasks;
mod types;
mod updates;

use serde::{Deserialize, Serialize};

pub use auto_trash::{auto_trash_done, AUTO_TRASH_DAYS_SETTING, DEFAULT_AUTO_TRASH_DAYS};
pub use columns::{
    create_column, delete_column, get_column, list_columns, move_column, rename_column,
    resolve_column, set_column_color, set_column_done,
};
pub use due::{list_due_tasks, DueTask, DueWhen};
pub use fields::{
    create_field, delete_field, field_value_id, fields_trashed_at, list_fields, move_field,
    purge_field, resolve_field, restore_field, set_field_value, update_field, Field, FieldKind,
    FieldOption, FieldOptionInput, FieldPatch, FieldValue, MAX_FIELDS, MAX_FIELD_NAME, MAX_OPTIONS,
    MAX_TEXT_VALUE, MAX_URL_VALUE,
};
pub use people::{list_people, resolve_or_create_people};
pub use tasks::{
    create_task, delete_task, empty_trash, get_task, list_all_tasks, list_sources, list_tasks,
    list_trash, move_task, move_task_to_project, project_of_task_code, purge_task, resolve_task,
    restore_task, trashed_at, update_task,
};
pub use types::{create_type, delete_type, list_types, resolve_type, update_type};
pub use updates::{
    add_task_update, delete_task_update, list_task_updates, restore_task_update,
    update_task_update, MAX_UPDATE_TEXT,
};

/// The columns a new workspace starts with, in order, with their status colours.
pub const DEFAULT_COLUMNS: &[(&str, &str)] = &[
    ("Pending", "pencil"),
    ("Inprocess", "blue"),
    ("Waiting confirm", "yellow"),
    ("Done", "green"),
    ("Blocking", "red"),
];

/// The task types a new workspace starts with, with their highlighter colours.
pub const DEFAULT_TYPES: &[(&str, &str)] = &[
    ("Bug", "pink"),
    ("Feature", "green"),
    ("Task", "blue"),
    ("Question", "yellow"),
];

/// A task's priorities, most urgent first (stored as these words; `None` = no priority).
pub const PRIORITIES: [&str; 4] = ["urgent", "high", "medium", "low"];

/// A priority as stored: one of [`PRIORITIES`] (case-insensitive); `""` = none.
pub fn valid_priority(priority: &str) -> crate::Result<Option<String>> {
    let p = priority.trim().to_lowercase();
    if p.is_empty() {
        return Ok(None);
    }
    if PRIORITIES.contains(&p.as_str()) {
        return Ok(Some(p));
    }
    Err(crate::Error::Invalid(format!(
        "\"{}\" is not a priority. Use one of: {}, or leave it empty for none.",
        priority.trim(),
        PRIORITIES.join(", ")
    )))
}

/// The column new tasks go to when none is given (falls back to the first column).
pub const DEFAULT_COLUMN_NAME: &str = "Pending";

/// The default column whose tasks are finished: seeded with `done` set (see [`Column::done`]).
pub const DONE_COLUMN_NAME: &str = "Done";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub id: String,
    pub name: String,
    /// Palette role of the status dot (see [`crate::COLORS`]).
    pub color: String,
    pub sort_key: String,
    /// Tasks in the column (not counting the trash).
    pub task_count: i64,
    /// Its tasks are finished: they get no due-date reminders. The default "Done" column starts with it set.
    pub done: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskType {
    pub id: String,
    pub name: String,
    /// Palette role of the highlighter mark behind the badge.
    pub color: String,
    pub sort_key: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub name: String,
    /// [`list_people`] only: the person's picture, a `data:image/…;base64,…` URL (a member's account picture, D121);
    /// left out when there is none, and on a task's assignees (look it up among the board's people).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub avatar: String,
    /// [`list_people`] only: a member of the project, so tasks can be given to them (D123). Always `false` on the
    /// personal board, where anyone can be assigned.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub member: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    /// The board it is on: the personal workspace's id or a project's.
    pub project_id: String,
    pub title: String,
    pub column_id: String,
    pub column_name: String,
    pub type_id: Option<String>,
    pub type_name: Option<String>,
    pub type_color: Option<String>,
    pub source: String,
    /// Markdown.
    pub description: String,
    /// Markdown: the task as its source has it (a ticket's text, an email…); `""` = none (D120).
    pub source_detail: String,
    /// The task's number on its board (D119); `None` until it has one (a task an older version created, before the
    /// server numbered it).
    pub number: Option<i64>,
    /// The task's code: its board's code and number, `WEB-00011`, or `#00011` on a board without a code; `""` without
    /// a number ([`task_code`]).
    pub code: String,
    /// Display name of who created it; `""` = unknown (before 1.5, the local profile).
    pub created_by: String,
    /// That person's id on the board (a project member's person); `""` = none.
    pub created_by_person: String,
    pub assignees: Vec<Person>,
    pub sort_key: String,
    /// Calendar date `YYYY-MM-DD` (no time, no zone); `None` = not set.
    pub start_date: Option<String>,
    /// Calendar date `YYYY-MM-DD`; `None` = not set. Never before `start_date` when both are set.
    pub due_date: Option<String>,
    /// One of [`PRIORITIES`]; `None` = no priority.
    pub priority: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// In the trash.
    pub deleted: bool,
    /// Custom field values by field id: active fields only, empty values left out (see [`FieldValue`]).
    pub values: std::collections::BTreeMap<String, FieldValue>,
}

/// A task's code (D119): its board's code and its number padded to five digits (`WEB-00011`, `WEB-123456`), `#00011`
/// on a board without a code, `""` without a number.
pub fn task_code(board_code: &str, number: Option<i64>) -> String {
    match number {
        None => String::new(),
        Some(n) if board_code.is_empty() => format!("#{n:05}"),
        Some(n) => format!("{board_code}-{n:05}"),
    }
}

/// The number a task code names on a board whose code is `board_code`: `WEB-00011`, `web-11` or `#11` (`#` works on
/// any board). `None` when `key` is not a code of that board.
pub(crate) fn number_of_code(board_code: &str, key: &str) -> Option<i64> {
    let key = key.trim();
    let digits = match key.strip_prefix('#') {
        Some(rest) => rest,
        None => {
            let (prefix, rest) = key.rsplit_once('-')?;
            if board_code.is_empty() || !prefix.trim().eq_ignore_ascii_case(board_code) {
                return None;
            }
            rest
        }
    };
    let digits = digits.trim();
    if digits.is_empty() || digits.len() > 15 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|n| *n > 0)
}

/// Where to put a task or column in its list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Position {
    #[default]
    Top,
    Bottom,
    /// 0-based index among the other items (past the end = bottom).
    Index(usize),
    /// Right before the item with this id.
    Before(String),
    /// Right after the item with this id.
    After(String),
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTask {
    pub title: String,
    /// Column id or name; default: "Pending" (or the first column).
    pub column: Option<String>,
    /// Type id or name; `None` or "" = no type.
    pub task_type: Option<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub description: String,
    /// Markdown (D120).
    #[serde(default)]
    pub source_detail: String,
    /// Names or ids; unknown names create people on the personal board. On a project, members only (D123).
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub position: Position,
    /// `YYYY-MM-DD`; `None` or "" = not set.
    #[serde(default)]
    pub start_date: Option<String>,
    /// `YYYY-MM-DD`; `None` or "" = not set. Not before the start date.
    #[serde(default)]
    pub due_date: Option<String>,
    /// One of [`PRIORITIES`]; `None` or "" = none.
    #[serde(default)]
    pub priority: Option<String>,
}

/// A partial update: `None` leaves a field as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskPatch {
    pub title: Option<String>,
    /// Type id or name; "" clears the type.
    pub task_type: Option<String>,
    pub source: Option<String>,
    pub description: Option<String>,
    /// Markdown (D120); "" clears it.
    pub source_detail: Option<String>,
    /// Replaces the whole list (names or ids; unknown names create people on the personal board, members only on a
    /// project, D123); `[]` clears it.
    pub assignees: Option<Vec<String>>,
    /// `YYYY-MM-DD`; "" clears it.
    pub start_date: Option<String>,
    /// `YYYY-MM-DD`; "" clears it.
    pub due_date: Option<String>,
    /// One of [`PRIORITIES`]; "" clears it.
    pub priority: Option<String>,
}

/// An entry of a task's timeline: when something happened (chosen by the person) and what.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskUpdate {
    pub id: String,
    pub task_id: String,
    /// When it happened: ms since the Unix epoch, UTC.
    pub at: i64,
    /// Markdown.
    pub text: String,
    /// Display name of who wrote it; may be empty.
    pub author: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// [`UPDATE_KIND_MOVE`] for a column change the app recorded (D94), `""` for an update someone wrote.
    pub kind: String,
    /// A column change: the name of the column the task left, as it was then; `""` otherwise.
    pub from_column: String,
    /// A column change: the name of the column it went to, as it was then; `""` otherwise.
    pub to_column: String,
    /// The author's person id on the board (a project member's person; D122); `""` = none (the personal board, the
    /// local profile, an AI app through MCP, or before 1.5).
    pub author_person: String,
}

/// The `kind` of a task update that records a column change (D94).
pub const UPDATE_KIND_MOVE: &str = "move";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTaskUpdate {
    /// When it happened (ms since the Unix epoch, UTC); default: now.
    #[serde(default)]
    pub at: Option<i64>,
    /// Markdown; trimmed, not empty, at most [`MAX_UPDATE_TEXT`] characters.
    pub text: String,
    /// Display name of who writes it, used only when the store has no author and nobody is signed in (the local
    /// profile); may be empty. Otherwise the author is the store's ([`crate::Store::set_author`]) or the signed-in
    /// person (D122).
    #[serde(default)]
    pub author: String,
}

/// A partial update of a task update: `None` leaves a field as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskUpdatePatch {
    pub at: Option<i64>,
    pub text: Option<String>,
}

/// Filters for [`list_tasks`] and [`list_all_tasks`]; empty = everything. On every board at once
/// ([`list_all_tasks`]), a column, person or type is matched by name on each board (an id stands for its name).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFilter {
    /// Column id or name.
    pub column: Option<String>,
    /// Person id or name.
    pub assignee: Option<String>,
    /// Type id or name.
    pub task_type: Option<String>,
    /// One of [`PRIORITIES`].
    #[serde(default)]
    pub priority: Option<String>,
    /// [`list_all_tasks`] only: the boards to list (ids, codes or names); empty = every board.
    #[serde(default)]
    pub projects: Vec<String>,
    /// Words that must all appear in the title or description (accent- and case-insensitive).
    pub text: Option<String>,
    pub limit: Option<usize>,
}

/// Creates the default columns and types of a new workspace (random ids: the local profile).
pub(crate) fn seed(tx: &rusqlite::Transaction<'_>, workspace_id: &str) -> crate::Result<()> {
    seed_with_ids(tx, workspace_id, |_, _| crate::new_id()).map(|_| ())
}

/// Creates the default columns and types with the ids `id_for(table, name)` gives (account databases use
/// deterministic ids, see [`crate::sync::seed_id`]). Rows whose id already exists are left alone. Returns the
/// `(table, id)` of every row it inserted.
pub(crate) fn seed_with_ids(
    conn: &rusqlite::Connection,
    workspace_id: &str,
    id_for: impl Fn(&str, &str) -> String,
) -> crate::Result<Vec<(&'static str, String)>> {
    let now = crate::now_ms();
    let mut inserted = Vec::new();
    for (table, defaults) in [
        ("board_columns", DEFAULT_COLUMNS),
        ("board_task_types", DEFAULT_TYPES),
    ] {
        let keys = crate::sortkey::spread(defaults.len());
        for ((name, color), key) in defaults.iter().zip(keys) {
            let id = id_for(table, name);
            let n = if table == "board_columns" {
                conn.execute(
                    "INSERT INTO board_columns (id, workspace_id, created_at, updated_at, name, color, sort_key, done)
                     VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7) ON CONFLICT (id) DO NOTHING",
                    rusqlite::params![
                        id,
                        workspace_id,
                        now,
                        name,
                        color,
                        key,
                        *name == DONE_COLUMN_NAME
                    ],
                )?
            } else {
                conn.execute(
                    &format!(
                        "INSERT INTO {table} (id, workspace_id, created_at, updated_at, name, color, sort_key)
                         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6) ON CONFLICT (id) DO NOTHING"
                    ),
                    rusqlite::params![id, workspace_id, now, name, color, key],
                )?
            };
            if n > 0 {
                inserted.push((table, id));
            }
        }
    }
    Ok(inserted)
}

/// The id of the column tasks go to by default ("Pending", else the first live column); `None` when the board
/// has no live column.
pub(crate) fn default_column_id(
    conn: &rusqlite::Connection,
    workspace_id: &str,
) -> crate::Result<Option<String>> {
    if columns::list(conn, workspace_id)?.is_empty() {
        return Ok(None);
    }
    Ok(Some(columns::default_column(conn, workspace_id)?.id))
}

/// A sort key that puts a task at the bottom of `column_id` (re-spreading the column when keys got too long).
pub(crate) fn bottom_task_key(
    conn: &rusqlite::Connection,
    workspace_id: &str,
    column_id: &str,
    task_id: Option<&str>,
) -> crate::Result<String> {
    tasks::key_at(conn, workspace_id, column_id, task_id, &Position::Bottom)
}

pub(crate) use columns::restore_one_if_none_left as restore_a_column_if_none_left;
pub(crate) use fields::{values_to_carry, CarriedValue, Matched, TargetFields};
pub(crate) use tasks::{next_number, rehome_orphan_tasks};

/// Finds the place for an item in `ordered` (sort keys, ascending, without the item itself) and returns a
/// sort key for it, or `None` when the list must be re-spread first.
pub(crate) fn key_for_position(
    ordered: &[(String, String)],
    position: &Position,
    kind: &'static str,
) -> crate::Result<Option<String>> {
    let index = match position {
        Position::Top => 0,
        Position::Bottom => ordered.len(),
        Position::Index(i) => (*i).min(ordered.len()),
        Position::Before(id) | Position::After(id) => {
            let i = ordered
                .iter()
                .position(|(oid, _)| oid == id)
                .ok_or_else(|| {
                    crate::Error::Invalid(format!(
                        "Can't place it next to {kind} {id}: that {kind} isn't in the target list."
                    ))
                })?;
            if matches!(position, Position::After(_)) {
                i + 1
            } else {
                i
            }
        }
    };
    let before = index.checked_sub(1).map(|i| ordered[i].1.as_str());
    let after = ordered.get(index).map(|(_, k)| k.as_str());
    // Sync can leave two neighbours with the same key (two devices moved a task to the same place offline). There is
    // no key between equal keys: ask the caller to re-spread the list first.
    if before.is_some() && before == after {
        return Ok(None);
    }
    let key = crate::sortkey::between(before, after)?;
    Ok((key.len() <= crate::sortkey::MAX_LEN).then_some(key))
}

#[cfg(test)]
mod tests;
