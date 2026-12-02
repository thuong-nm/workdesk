//! `board_*` tools: the kanban board (columns, tasks, types, people, trash). Every tool is a thin call into
//! `workdesk_core::board`; this file only shapes parameters and results for Claude.

use std::collections::HashMap;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use workdesk_core::board::{self, Column, NewTask, Position, Task, TaskFilter, TaskPatch};
use workdesk_core::text::name_key;
use workdesk_core::{Error, Store};

use crate::output::{column_ref, people_out, ColumnOut, Ref, TaskFull, TaskSummary, TypeOut};
use crate::position::{position_or, PositionArg};
use crate::{ToolError, WorkdeskServer};

/// Default and maximum `limit` of board_list_tasks.
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 200;

// ---------------------------------------------------------------------------------------------- params

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ListTasksParams {
    /// Only tasks in this column: its id or name (case-insensitive, e.g. "done"). Omit for every column.
    pub column: Option<String>,
    /// Only tasks assigned to this person: id or name (case-insensitive). Omit for everyone.
    pub assignee: Option<String>,
    /// Only tasks of this type: id or name (case-insensitive, e.g. "bug"). Omit for every type.
    #[serde(rename = "type")]
    pub task_type: Option<String>,
    /// Search text: every word must appear in the title or the description. Case- and accent-insensitive
    /// ("dang" finds "Đặng"). Omit to list without searching.
    pub query: Option<String>,
    /// Most tasks to return (default 50, max 200). The result says how many more matched.
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct TaskParams {
    /// The task's id (preferred; from board_list_tasks) or its exact title (case-insensitive).
    pub task: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateTaskParams {
    /// The task's title (required, one line).
    pub title: String,
    /// Column to put it in: id or name (case-insensitive). Default "Pending" (or the first column if
    /// there is no Pending column).
    pub column: Option<String>,
    /// Task type: id or name (case-insensitive), e.g. "Bug", "Feature", "Task", "Question" (see
    /// board_list_types). Default: no type.
    #[serde(rename = "type")]
    pub task_type: Option<String>,
    /// Free text saying where the task came from (an email, a meeting, a URL, a person…). Default empty.
    pub source: Option<String>,
    /// The task's description in markdown. Default empty.
    pub description: Option<String>,
    /// People to assign, by name or id (names are case-insensitive). A name nobody has yet creates that
    /// person. Default: nobody.
    pub assignees: Option<Vec<String>>,
    /// Where in the column: "top" (default), "bottom", or a 1-based number (1 = top).
    pub position: Option<PositionArg>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateTaskParams {
    /// The task's id (preferred) or its exact title (case-insensitive).
    pub task: String,
    /// New title. Omit to keep it.
    pub title: Option<String>,
    /// New type: id or name (case-insensitive). "" removes the type. Omit to keep it.
    #[serde(rename = "type")]
    pub task_type: Option<String>,
    /// New source text. "" clears it. Omit to keep it.
    pub source: Option<String>,
    /// New description in markdown; replaces the whole description. "" clears it. Omit to keep it.
    pub description: Option<String>,
    /// The complete new list of assignees (names or ids; unknown names create people). It replaces the
    /// current list, so include the people to keep; [] removes everyone. Omit to keep the list.
    pub assignees: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct MoveTaskParams {
    /// The task's id (preferred) or its exact title (case-insensitive).
    pub task: String,
    /// Target column: id or name (case-insensitive). Omit to reorder within the task's current column.
    pub column: Option<String>,
    /// Where in the target column: "top" (default), "bottom", or a 1-based number (1 = top).
    pub position: Option<PositionArg>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateColumnParams {
    /// The new column's name (must not match an existing column, ignoring case).
    pub name: String,
    /// Status-dot colour: one of pencil, blue, yellow, green, pink, orange, red. Default "pencil".
    pub color: Option<String>,
    /// Where on the board: "top" = leftmost, "bottom" = rightmost (default), or a 1-based number
    /// (1 = leftmost).
    pub position: Option<PositionArg>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct RenameColumnParams {
    /// The column: id or current name (case-insensitive).
    pub column: String,
    /// The new name.
    pub new_name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct MoveColumnParams {
    /// The column: id or name (case-insensitive).
    pub column: String,
    /// Where on the board: "top" = leftmost, "bottom" = rightmost, or a 1-based number (1 = leftmost).
    pub position: PositionArg,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct SetColumnColorParams {
    /// The column: id or name (case-insensitive).
    pub column: String,
    /// One of pencil, blue, yellow, green, pink, orange, red.
    pub color: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct DeleteColumnParams {
    /// The column to delete: id or name (case-insensitive).
    pub column: String,
    /// Where its tasks go (id or name): required when the column still has tasks; they are added at the
    /// bottom of that column. Omit for an empty column.
    pub move_tasks_to: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateTypeParams {
    /// The new type's name (must not match an existing type, ignoring case).
    pub name: String,
    /// Highlighter colour of its badge: one of pencil, blue, yellow, green, pink, orange, red. Default
    /// "yellow".
    pub color: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateTypeParams {
    /// The type: id or current name (case-insensitive).
    #[serde(rename = "type")]
    pub task_type: String,
    /// New name. Omit to keep it.
    pub new_name: Option<String>,
    /// New colour: one of pencil, blue, yellow, green, pink, orange, red. Omit to keep it.
    pub color: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct TypeParams {
    /// The type: id or name (case-insensitive).
    #[serde(rename = "type")]
    pub task_type: String,
}

// ----------------------------------------------------------------------------------------------- tools

#[tool_router(router = board_router, vis = "pub(crate)")]
impl WorkdeskServer {
    #[tool(
        description = "List the board's columns from left to right: id, name, colour, number of tasks and \
                       1-based position. Also says which column new tasks go to by default.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_columns(&self) -> CallToolResult {
        self.run(|s| {
            let columns = board::list_columns(s)?;
            let default = default_column(&columns).map(column_ref);
            Ok(json!({
                "columns": columns_out(&columns),
                "default_column_for_new_tasks": default,
            }))
        })
        .await
    }

    #[tool(
        description = "List or search tasks on the board, in board order (columns left to right, then top to \
                       bottom). All filters are optional and combine: column, assignee, type (ids or \
                       case-insensitive names) and query (words that must all appear in the title or \
                       description, ignoring case and accents). Returns each task's id, title, column \
                       {id, name}, type {id, name, color} or null, source, assignees [{id, name}], 1-based \
                       position in its column and the first 200 characters of its description (use \
                       board_get_task for the full markdown). Returns at most `limit` tasks (default 50, \
                       max 200) and says how many matched and were omitted. Tasks in the trash are not \
                       included (see board_list_trash).",
        annotations(read_only_hint = true)
    )]
    async fn board_list_tasks(&self, Parameters(p): Parameters<ListTasksParams>) -> CallToolResult {
        self.run(move |s| {
            let limit = p
                .limit
                .map_or(DEFAULT_LIMIT, |l| (l as usize).clamp(1, MAX_LIMIT));
            let filter = TaskFilter {
                column: p.column,
                assignee: p.assignee,
                task_type: p.task_type,
                text: p.query,
                limit: None,
            };
            let matched = board::list_tasks(s, &filter)?;
            let positions = positions(s)?;
            let tasks: Vec<TaskSummary> = matched
                .iter()
                .take(limit)
                .map(|t| with_position(TaskSummary::from(t), &positions, &t.id))
                .collect();
            let omitted = matched.len() - tasks.len();
            let mut out = json!({
                "matched": matched.len(),
                "returned": tasks.len(),
                "omitted": omitted,
                "tasks": tasks,
            });
            if omitted > 0 {
                out["note"] = json!(format!(
                    "{omitted} more task(s) matched. Narrow the filters or raise `limit` (max {MAX_LIMIT})."
                ));
            }
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Get one task with its full markdown description: id, title, column {id, name}, type, \
                       source, assignees, 1-based position in its column, whether it is in the trash, and \
                       created/updated times (UTC). The task can be given by id or by exact title \
                       (case-insensitive); tasks in the trash can be fetched too.",
        annotations(read_only_hint = true)
    )]
    async fn board_get_task(&self, Parameters(p): Parameters<TaskParams>) -> CallToolResult {
        self.run(move |s| {
            let task = resolve_task_any(s, &p.task)?;
            full_with_position(s, &task)
        })
        .await
    }

    #[tool(
        description = "Create a task. Only `title` is required. It goes to the \"Pending\" column unless \
                       `column` is given, at the top unless `position` says otherwise. `description` is \
                       markdown. `type` and `column` take ids or case-insensitive names; `assignees` takes \
                       names or ids, and a name nobody has yet creates that person. Returns the new task \
                       with its id."
    )]
    async fn board_create_task(
        &self,
        Parameters(p): Parameters<CreateTaskParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let input = NewTask {
                title: p.title,
                column: p.column,
                task_type: p.task_type,
                source: p.source.unwrap_or_default(),
                description: p.description.unwrap_or_default(),
                assignees: p.assignees.unwrap_or_default(),
                position: position_or(p.position.as_ref(), Position::Top)?,
            };
            let task = board::create_task(s, input)?;
            full_with_position(s, &task)
        })
        .await
    }

    #[tool(
        description = "Change a task's fields. Only the fields you pass change; omit the others. `type`: id \
                       or name, \"\" removes the type. `description`: markdown, replaces the whole \
                       description. `assignees`: the complete new list (names or ids; unknown names create \
                       people), [] removes everyone. To change the column or order use board_move_task. \
                       Returns the updated task."
    )]
    async fn board_update_task(
        &self,
        Parameters(p): Parameters<UpdateTaskParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            if p.title.is_none()
                && p.task_type.is_none()
                && p.source.is_none()
                && p.description.is_none()
                && p.assignees.is_none()
            {
                return Err(ToolError::new(
                    "Nothing to change: pass at least one of title, type, source, description or \
                     assignees. To move the task use board_move_task.",
                ));
            }
            let patch = TaskPatch {
                title: p.title,
                task_type: p.task_type,
                source: p.source,
                description: p.description,
                assignees: p.assignees,
            };
            let task = board::update_task(s, &p.task, patch)?;
            full_with_position(s, &task)
        })
        .await
    }

    #[tool(
        description = "Move a task to another column (id or case-insensitive name, e.g. \"Done\") and/or to \
                       another place in a column. `position`: \"top\" (default), \"bottom\" or a 1-based \
                       number (1 = top). Omit `column` to reorder within the current column. Returns the \
                       task with its new column and position, and the column it came from."
    )]
    async fn board_move_task(&self, Parameters(p): Parameters<MoveTaskParams>) -> CallToolResult {
        self.run(move |s| {
            let position = position_or(p.position.as_ref(), Position::Top)?;
            let before = board::resolve_task(s, &p.task)?;
            let task = board::move_task(s, &before.id, p.column.as_deref(), position)?;
            let positions = positions(s)?;
            Ok(json!({
                "task": with_position(TaskSummary::from(&task), &positions, &task.id),
                "moved_from": Ref { id: before.column_id, name: before.column_name },
            }))
        })
        .await
    }

    #[tool(
        description = "Delete a task by moving it to the trash (it can be restored with board_restore_task; \
                       board_purge_task deletes it for good). Returns the trashed task."
    )]
    async fn board_delete_task(&self, Parameters(p): Parameters<TaskParams>) -> CallToolResult {
        self.run(move |s| {
            let task = board::delete_task(s, &p.task)?;
            Ok(json!({
                "moved_to_trash": TaskSummary::from(&task),
                "hint": "board_restore_task brings it back.",
            }))
        })
        .await
    }

    #[tool(
        description = "Take a task out of the trash. It goes back to the top of its column (or of the \
                       default column if its column was deleted). The task can be given by id or exact \
                       title (see board_list_trash). Returns the restored task."
    )]
    async fn board_restore_task(&self, Parameters(p): Parameters<TaskParams>) -> CallToolResult {
        self.run(move |s| {
            let found = resolve_task_any(s, &p.task)?;
            let task = board::restore_task(s, &found.id)?;
            let positions = positions(s)?;
            Ok(json!({
                "restored": with_position(TaskSummary::from(&task), &positions, &task.id),
            }))
        })
        .await
    }

    #[tool(
        description = "List the tasks in the trash, most recently deleted first (updated_at is when they \
                       were deleted). Same fields as board_list_tasks.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_trash(&self) -> CallToolResult {
        self.run(|s| {
            let tasks: Vec<TaskSummary> = board::list_trash(s)?
                .iter()
                .map(TaskSummary::from)
                .collect();
            Ok(json!({ "count": tasks.len(), "tasks": tasks }))
        })
        .await
    }

    #[tool(
        description = "Permanently delete one task that is already in the trash (id or exact title). This \
                       cannot be undone. A task that is not in the trash must be deleted with \
                       board_delete_task first.",
        annotations(destructive_hint = true)
    )]
    async fn board_purge_task(&self, Parameters(p): Parameters<TaskParams>) -> CallToolResult {
        self.run(move |s| {
            let task = resolve_task_any(s, &p.task)?;
            board::purge_task(s, &task.id)?;
            Ok(json!({ "purged": { "id": task.id, "title": task.title } }))
        })
        .await
    }

    #[tool(
        description = "Permanently delete every task in the trash. This cannot be undone. Returns how many \
                       tasks were removed.",
        annotations(destructive_hint = true)
    )]
    async fn board_empty_trash(&self) -> CallToolResult {
        self.run(|s| Ok(json!({ "purged_count": board::empty_trash(s)? })))
            .await
    }

    #[tool(
        description = "Add a column to the board. `color` is the status-dot colour: one of pencil, blue, \
                       yellow, green, pink, orange, red (default pencil). `position`: \"top\" = leftmost, \
                       \"bottom\" = rightmost (default), or a 1-based number (1 = leftmost). Column names are \
                       unique, ignoring case. Returns the new column."
    )]
    async fn board_create_column(
        &self,
        Parameters(p): Parameters<CreateColumnParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let position = p.position.as_ref().map(PositionArg::to_core).transpose()?;
            let column = board::create_column(s, &p.name, p.color.as_deref(), position)?;
            column_out(s, &column.id)
        })
        .await
    }

    #[tool(
        description = "Rename a column (given by id or current name, case-insensitive). Its tasks stay in \
                       it. Returns the column."
    )]
    async fn board_rename_column(
        &self,
        Parameters(p): Parameters<RenameColumnParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let column = board::rename_column(s, &p.column, &p.new_name)?;
            column_out(s, &column.id)
        })
        .await
    }

    #[tool(
        description = "Move a column to another place on the board. `position`: \"top\" = leftmost, \
                       \"bottom\" = rightmost, or a 1-based number (1 = leftmost). Returns the column with \
                       its new position."
    )]
    async fn board_move_column(
        &self,
        Parameters(p): Parameters<MoveColumnParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let column = board::move_column(s, &p.column, p.position.to_core()?)?;
            column_out(s, &column.id)
        })
        .await
    }

    #[tool(
        description = "Change a column's status-dot colour: one of pencil, blue, yellow, green, pink, \
                       orange, red. Returns the column."
    )]
    async fn board_set_column_color(
        &self,
        Parameters(p): Parameters<SetColumnColorParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let column = board::set_column_color(s, &p.column, &p.color)?;
            column_out(s, &column.id)
        })
        .await
    }

    #[tool(
        description = "Delete a column. If it still has tasks, `move_tasks_to` (another column's id or name) \
                       is required and its tasks are added at the bottom of that column; otherwise the call \
                       fails and lists the other columns. The last remaining column can't be deleted.",
        annotations(destructive_hint = true)
    )]
    async fn board_delete_column(
        &self,
        Parameters(p): Parameters<DeleteColumnParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let column = board::resolve_column(s, &p.column)?;
            let target = p
                .move_tasks_to
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| board::resolve_column(s, t))
                .transpose()?;
            board::delete_column(s, &column.id, target.as_ref().map(|t| t.id.as_str()))?;
            Ok(json!({
                "deleted": column_ref(&column),
                "tasks_moved": if target.is_some() { column.task_count } else { 0 },
                "moved_to": target.as_ref().map(column_ref),
            }))
        })
        .await
    }

    #[tool(
        description = "List the task types (e.g. Bug, Feature, Task, Question) with id, name and badge \
                       colour.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_types(&self) -> CallToolResult {
        self.run(|s| {
            let types: Vec<TypeOut> = board::list_types(s)?.iter().map(TypeOut::from).collect();
            Ok(json!({ "types": types }))
        })
        .await
    }

    #[tool(
        description = "Add a task type. `color` is the badge's highlighter colour: one of pencil, blue, \
                       yellow, green, pink, orange, red (default yellow). Type names are unique, ignoring \
                       case. Returns the new type."
    )]
    async fn board_create_type(
        &self,
        Parameters(p): Parameters<CreateTypeParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let t = board::create_type(s, &p.name, p.color.as_deref())?;
            Ok(TypeOut::from(&t))
        })
        .await
    }

    #[tool(
        description = "Rename and/or recolour a task type (given by id or current name, case-insensitive). \
                       Pass `new_name`, `color` or both. Returns the type."
    )]
    async fn board_update_type(
        &self,
        Parameters(p): Parameters<UpdateTypeParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            if p.new_name.is_none() && p.color.is_none() {
                return Err(ToolError::new(
                    "Nothing to change: pass `new_name`, `color` (pencil, blue, yellow, green, pink, \
                     orange, red) or both.",
                ));
            }
            let t = board::update_type(s, &p.task_type, p.new_name.as_deref(), p.color.as_deref())?;
            Ok(TypeOut::from(&t))
        })
        .await
    }

    #[tool(
        description = "Delete a task type. Tasks of that type are kept and left without a type. Returns how \
                       many tasks lost the type.",
        annotations(destructive_hint = true)
    )]
    async fn board_delete_type(&self, Parameters(p): Parameters<TypeParams>) -> CallToolResult {
        self.run(move |s| {
            let t = board::resolve_type(s, &p.task_type)?;
            let affected = board::delete_type(s, &t.id)?;
            Ok(json!({
                "deleted": TypeOut::from(&t),
                "tasks_left_without_type": affected,
            }))
        })
        .await
    }

    #[tool(
        description = "List the people known to the workspace (everyone who has been assigned to a task), \
                       with id and name, alphabetically, and how many live tasks each is assigned to. \
                       Assigning a new name in board_create_task or board_update_task creates a person.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_people(&self) -> CallToolResult {
        self.run(|s| {
            let people = board::list_people(s)?;
            let mut counts: HashMap<String, usize> = HashMap::new();
            for t in board::list_tasks(s, &TaskFilter::default())? {
                for a in t.assignees {
                    *counts.entry(a.id).or_default() += 1;
                }
            }
            let out: Vec<_> = people_out(&people)
                .into_iter()
                .map(|p| {
                    let n = counts.get(&p.id).copied().unwrap_or(0);
                    json!({ "id": p.id, "name": p.name, "assigned_tasks": n })
                })
                .collect();
            Ok(json!({ "people": out }))
        })
        .await
    }
}

// --------------------------------------------------------------------------------------------- helpers

/// The column new tasks go to: core's rule ("Pending", else the first column).
fn default_column(columns: &[Column]) -> Option<&Column> {
    let pending = name_key(board::DEFAULT_COLUMN_NAME);
    columns
        .iter()
        .find(|c| name_key(&c.name) == pending)
        .or_else(|| columns.first())
}

fn columns_out(columns: &[Column]) -> Vec<ColumnOut> {
    columns
        .iter()
        .enumerate()
        .map(|(i, c)| ColumnOut::new(c, i))
        .collect()
}

/// The column with this id, with its 1-based position on the board.
fn column_out(s: &Store, id: &str) -> Result<ColumnOut, ToolError> {
    let columns = board::list_columns(s)?;
    columns
        .iter()
        .enumerate()
        .find(|(_, c)| c.id == id)
        .map(|(i, c)| ColumnOut::new(c, i))
        .ok_or_else(|| ToolError::new(format!("Column {id} disappeared; call board_list_columns.")))
}

/// 1-based position of every live task in its column.
fn positions(s: &Store) -> Result<HashMap<String, usize>, ToolError> {
    let mut out = HashMap::new();
    let mut column = String::new();
    let mut index = 0;
    for t in board::list_tasks(s, &TaskFilter::default())? {
        if t.column_id != column {
            column = t.column_id.clone();
            index = 0;
        }
        index += 1;
        out.insert(t.id, index);
    }
    Ok(out)
}

fn with_position(mut t: TaskSummary, positions: &HashMap<String, usize>, id: &str) -> TaskSummary {
    t.position = positions.get(id).copied();
    t
}

fn full_with_position(s: &Store, task: &Task) -> Result<TaskFull, ToolError> {
    let mut out = TaskFull::from(task);
    if !task.deleted {
        out.position = positions(s)?.get(&task.id).copied();
    }
    Ok(out)
}

/// A task by id, or by exact title among live tasks and then among tasks in the trash (core only matches
/// titles of live tasks).
fn resolve_task_any(s: &Store, key: &str) -> Result<Task, ToolError> {
    let not_found = match board::resolve_task(s, key) {
        Err(e @ Error::NotFound { .. }) => e,
        other => return other.map_err(Into::into),
    };
    let k = name_key(key);
    let mut hits: Vec<Task> = board::list_trash(s)?
        .into_iter()
        .filter(|t| name_key(&t.title) == k)
        .collect();
    match hits.len() {
        0 => Err(not_found.into()),
        1 => Ok(hits.remove(0)),
        n => Err(ToolError::new(format!(
            "\"{}\" matches {n} tasks in the trash: {}. Use the id instead.",
            key.trim(),
            hits.iter()
                .map(|t| format!("\"{}\" ({})", t.title, t.id))
                .collect::<Vec<_>>()
                .join("; ")
        ))),
    }
}
