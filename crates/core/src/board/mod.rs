//! The Board module: a kanban board of columns and tasks.
//!
//! Functions take a "reference" string wherever a column, type, person or task is named: an id, or a name
//! (case-insensitive; for tasks, an exact title). The UI passes ids; Claude (MCP) can pass names.

mod columns;
mod people;
mod tasks;
mod types;

use serde::{Deserialize, Serialize};

pub use columns::{
    create_column, delete_column, get_column, list_columns, move_column, rename_column,
    resolve_column, set_column_color,
};
pub use people::{list_people, resolve_or_create_people};
pub use tasks::{
    create_task, delete_task, empty_trash, get_task, list_sources, list_tasks, list_trash,
    move_task, purge_task, resolve_task, restore_task, update_task,
};
pub use types::{create_type, delete_type, list_types, resolve_type, update_type};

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

/// The column new tasks go to when none is given (falls back to the first column).
pub const DEFAULT_COLUMN_NAME: &str = "Pending";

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
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub column_id: String,
    pub column_name: String,
    pub type_id: Option<String>,
    pub type_name: Option<String>,
    pub type_color: Option<String>,
    pub source: String,
    /// Markdown.
    pub description: String,
    pub assignees: Vec<Person>,
    pub sort_key: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// In the trash.
    pub deleted: bool,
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
    /// Names or ids; unknown names create people.
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub position: Position,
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
    /// Replaces the whole list (names or ids; unknown names create people); `[]` clears it.
    pub assignees: Option<Vec<String>>,
}

/// Filters for [`list_tasks`]; empty = everything.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFilter {
    /// Column id or name.
    pub column: Option<String>,
    /// Person id or name.
    pub assignee: Option<String>,
    /// Type id or name.
    pub task_type: Option<String>,
    /// Words that must all appear in the title or description (accent- and case-insensitive).
    pub text: Option<String>,
    pub limit: Option<usize>,
}

/// Creates the default columns and types of a new workspace (random ids: the local profile).
pub(crate) fn seed(tx: &rusqlite::Transaction<'_>, workspace_id: &str) -> crate::Result<()> {
    seed_with_ids(tx, workspace_id, |_, _| crate::new_id())
}

/// Creates the default columns and types with the ids `id_for(table, name)` gives (account databases use
/// deterministic ids, see [`crate::sync::seed_id`]). Rows whose id already exists are left alone.
pub(crate) fn seed_with_ids(
    conn: &rusqlite::Connection,
    workspace_id: &str,
    id_for: impl Fn(&str, &str) -> String,
) -> crate::Result<()> {
    let now = crate::now_ms();
    let keys = crate::sortkey::spread(DEFAULT_COLUMNS.len());
    for ((name, color), key) in DEFAULT_COLUMNS.iter().zip(keys) {
        conn.execute(
            "INSERT INTO board_columns (id, workspace_id, created_at, updated_at, name, color, sort_key)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6) ON CONFLICT (id) DO NOTHING",
            rusqlite::params![
                id_for("board_columns", name),
                workspace_id,
                now,
                name,
                color,
                key
            ],
        )?;
    }
    let keys = crate::sortkey::spread(DEFAULT_TYPES.len());
    for ((name, color), key) in DEFAULT_TYPES.iter().zip(keys) {
        conn.execute(
            "INSERT INTO board_task_types (id, workspace_id, created_at, updated_at, name, color, sort_key)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6) ON CONFLICT (id) DO NOTHING",
            rusqlite::params![
                id_for("board_task_types", name),
                workspace_id,
                now,
                name,
                color,
                key
            ],
        )?;
    }
    Ok(())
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
pub(crate) use tasks::rehome_orphan_tasks;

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
