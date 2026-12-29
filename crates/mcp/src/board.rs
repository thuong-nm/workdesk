//! `board_*` tools: the kanban boards — the user's personal board and the projects (shared boards) of a signed-in
//! account — with their columns, tasks, types, people, trash, task timelines and custom fields. Every board tool takes
//! an optional `project` (default: the board the app shows). Every tool is a thin call into `workdesk_core::board` /
//! `workdesk_core::projects`; this file only shapes parameters and results for the AI app.

use std::collections::HashMap;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router, Peer, RoleServer};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use workdesk_core::board::{
    self, Column, Field, FieldKind, FieldOptionInput, NewTask, NewTaskUpdate, Position, Task,
    TaskFilter, TaskPatch,
};
use workdesk_core::projects;
use workdesk_core::text::name_key;
use workdesk_core::{Error, Store};

use crate::output::{
    column_ref, iso_utc, parse_when, people_out, ColumnOut, DueTaskOut, FieldOut, InvitationOut,
    ProjectOut, Ref, TaskFull, TaskSummary, TrashedOut, TypeOut, UpdateOut,
};
use crate::position::{position_or, PositionArg};
use crate::{client, ToolError, WorkdeskServer};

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
    /// Only tasks of this priority: "urgent", "high", "medium" or "low". Omit for any priority.
    pub priority: Option<String>,
    /// Search text: every word must appear in the title or the description. Case- and accent-insensitive
    /// ("dang" finds "Đặng"). A task's code or number ("WEB-11", "11") finds that task too. Omit to list without
    /// searching.
    pub query: Option<String>,
    /// Most tasks to return (default 50, max 200). The result says how many more matched.
    pub limit: Option<u32>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct TaskParams {
    /// The task's id (preferred; from board_list_tasks), its code (e.g. "WEB-00011", "WEB-11", or "#11" on the
    /// board in use) or its exact title (case-insensitive).
    pub task: String,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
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
    /// The task as its source has it, in markdown (a ticket's text, an email's body…; at most 100,000
    /// characters). The app shows it behind a "Show source detail" button. Default empty.
    pub source_detail: Option<String>,
    /// People to assign, by name or id (names are case-insensitive). On the personal board a name nobody has yet
    /// creates that person; on a project only its members can be assigned (see board_list_people). Default:
    /// nobody.
    pub assignees: Option<Vec<String>>,
    /// Where in the column: "top" (default), "bottom", or a 1-based number (1 = top).
    pub position: Option<PositionArg>,
    /// When work starts: a calendar date "YYYY-MM-DD" (no time). Default: none.
    pub start_date: Option<String>,
    /// When it is due: a calendar date "YYYY-MM-DD" (no time), not before `start_date`. Default: none.
    pub due_date: Option<String>,
    /// How urgent it is: "urgent", "high", "medium" or "low". Default: none.
    pub priority: Option<String>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateTaskParams {
    /// The task's id (preferred), its code (e.g. "WEB-00011", "WEB-11", or "#11" on the board in use) or its exact
    /// title (case-insensitive).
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
    /// New source detail in markdown (the task as its source has it); replaces it. "" clears it. Omit to keep it.
    pub source_detail: Option<String>,
    /// The complete new list of assignees (names or ids). On the personal board unknown names create people; on a
    /// project only its members can be assigned. It replaces the current list, so include the people to keep;
    /// [] removes everyone. Omit to keep the list.
    pub assignees: Option<Vec<String>>,
    /// New start date "YYYY-MM-DD" (a calendar day, no time). "" clears it. Omit to keep it.
    pub start_date: Option<String>,
    /// New due date "YYYY-MM-DD" (a calendar day, no time), not before the start date. "" clears it. Omit to keep it.
    pub due_date: Option<String>,
    /// New priority: "urgent", "high", "medium" or "low". "" clears it. Omit to keep it.
    pub priority: Option<String>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct MoveTaskParams {
    /// The task's id (preferred), its code (e.g. "WEB-00011", "WEB-11", or "#11" on the board in use) or its exact
    /// title (case-insensitive).
    pub task: String,
    /// Target column: id or name (case-insensitive). Omit to reorder within the task's current column.
    pub column: Option<String>,
    /// Where in the target column: "top" (default), "bottom", or a 1-based number (1 = top).
    pub position: Option<PositionArg>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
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
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct RenameColumnParams {
    /// The column: id or current name (case-insensitive).
    pub column: String,
    /// The new name.
    pub new_name: String,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct MoveColumnParams {
    /// The column: id or name (case-insensitive).
    pub column: String,
    /// Where on the board: "top" = leftmost, "bottom" = rightmost, or a 1-based number (1 = leftmost).
    pub position: PositionArg,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct SetColumnColorParams {
    /// The column: id or name (case-insensitive).
    pub column: String,
    /// One of pencil, blue, yellow, green, pink, orange, red.
    pub color: String,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct SetColumnDoneParams {
    /// The column: id or name (case-insensitive).
    pub column: String,
    /// true: the column holds finished tasks (they get no due-date reminders); false: it does not.
    pub done: bool,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ListDueParams {
    /// Today's date in the user's time zone, "YYYY-MM-DD".
    pub today: String,
    /// The last due date to include, "YYYY-MM-DD" (default: today). E.g. tomorrow's date for "due by tomorrow".
    pub until: Option<String>,
    /// Only this project (board): its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board; see
    /// board_list_projects). Omit for every board.
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct DeleteColumnParams {
    /// The column to delete: id or name (case-insensitive).
    pub column: String,
    /// Where its tasks go (id or name): required when the column still has tasks; they are added at the
    /// bottom of that column. Omit for an empty column.
    pub move_tasks_to: Option<String>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateTypeParams {
    /// The new type's name (must not match an existing type, ignoring case).
    pub name: String,
    /// Highlighter colour of its badge: one of pencil, blue, yellow, green, pink, orange, red. Default
    /// "yellow".
    pub color: Option<String>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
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
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct TypeParams {
    /// The type: id or name (case-insensitive).
    #[serde(rename = "type")]
    pub task_type: String,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ListTrashParams {
    /// true: the trash of every board at once (the personal board and every project), each task with its project.
    /// Omit for one board's trash.
    pub all_projects: Option<bool>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ProjectParams {
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateProjectParams {
    /// The new project's name (1–100 characters; must not match another board's name, ignoring case).
    pub name: String,
    /// Its short code (required): 2–10 letters A–Z or digits, starting with a letter, e.g. "WEB" (written upper
    /// case; must not be another board's code). The board tools then take it as `project`.
    pub code: String,
    /// One emoji as its icon (optional; a picture can be chosen in the app).
    pub icon: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct AddTaskUpdateParams {
    /// The task's id (preferred), its code (e.g. "WEB-00011", "WEB-11", or "#11" on the board in use) or its exact
    /// title (case-insensitive).
    pub task: String,
    /// What happened, in plain text (line breaks kept; at most 10000 characters).
    pub text: String,
    /// When it happened, ISO 8601: a date "2026-03-14" (counted as midday UTC) or a date and time
    /// "2026-03-14T09:30" (UTC) / "2026-03-14T09:30+07:00". Default: now.
    pub at: Option<String>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateFieldParams {
    /// The field's name (1–100 characters; must not match another field of the board, ignoring case).
    pub name: String,
    /// What it holds: text, number, select (one option), multi_select (several options), date ("YYYY-MM-DD"),
    /// checkbox (true/false) or url. Can't be changed later.
    pub kind: String,
    /// The choices of a select or multi_select field, by name, in order (colours are picked in turn). Omit for the
    /// other kinds.
    pub options: Option<Vec<String>>,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct SetFieldValueParams {
    /// The task's id (preferred), its code (e.g. "WEB-00011", "WEB-11", or "#11" on the board in use) or its exact
    /// title (case-insensitive).
    pub task: String,
    /// The custom field: its code (e.g. "WEB"), id or name (case-insensitive; see board_list_fields).
    pub field: String,
    /// The value, by the field's kind: text or url a string; number a number; date "YYYY-MM-DD"; checkbox true or
    /// false; select one option's name (or id); multi_select a list of option names (or ids), which replaces the
    /// current list. null clears the field.
    pub value: Value,
    /// The project (board) to work on: its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own board). Omit
    /// for the board the Workdesk app shows (see board_list_projects).
    pub project: Option<String>,
}

// ----------------------------------------------------------------------------------------------- tools

#[tool_router(router = board_router, vis = "pub(crate)")]
impl WorkdeskServer {
    #[tool(
        description = "List the boards: the user's personal board and, for a signed-in Workdesk account, its \
                       projects (boards shared with other people). Each has an id, name, code (a short name such \
                       as \"WEB\" that every board tool takes as `project`), icon, whether it is the \
                       personal one, whether it is the one the app shows (`current`: what board tools use \
                       when `project` is omitted), the user's role (owner; manager: every task and the board; \
                       developer: sees and changes only the tasks assigned to them, can't delete tasks or change \
                       columns, types, people or fields), its members and pending invitations, and whether the \
                       sync server knows it yet. Also lists invitations to the \
                       user waiting to be accepted in the app.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_projects(&self) -> CallToolResult {
        self.run(|s| {
            let all = projects::list_projects(s)?;
            let account = s.account_workspace_id()?.is_some();
            let invitations: Vec<InvitationOut> = if account {
                projects::invitations(s)?
                    .iter()
                    .map(InvitationOut::from)
                    .collect()
            } else {
                Vec::new()
            };
            let mut out = json!({
                "projects": all.iter().map(ProjectOut::from).collect::<Vec<_>>(),
                "invitations": invitations,
            });
            if !account {
                out["note"] = json!(
                    "Projects need a Workdesk account: the user can sign in from the Workdesk app to create \
                     projects and share them."
                );
            }
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Create a project: a new board (with the default columns and types) owned by the \
                       signed-in user, that they can share with other people from the Workdesk app. Needs a \
                       signed-in Workdesk account. `code` is required: a short name of 2–10 letters or digits \
                       (e.g. \"WEB\"); `icon` is an optional emoji. It is created here at once and registered on \
                       the sync server at the app's next sync. Work on it by passing its code, name or id as \
                       `project` to the board tools. Returns the project."
    )]
    async fn board_create_project(
        &self,
        Parameters(p): Parameters<CreateProjectParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let icon = p
                .icon
                .as_deref()
                .map(str::trim)
                .filter(|i| !i.is_empty())
                .map(|i| format!("emoji:{}", i.strip_prefix("emoji:").unwrap_or(i)))
                .unwrap_or_default();
            let created = projects::create_project(s, &p.name, &p.code, &icon)?;
            Ok(json!({
                "project": ProjectOut::from(&created),
                "note": "The Workdesk app registers it on the sync server at its next sync (while it runs signed \
                         in); then the user can invite people to it from the app.",
            }))
        })
        .await
    }

    #[tool(
        description = "List the board's columns from left to right: id, name, colour, number of tasks and \
                       1-based position. Also says which column new tasks go to by default.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_columns(&self, Parameters(p): Parameters<ProjectParams>) -> CallToolResult {
        self.run(move |s| {
            let project = p.project.as_deref();
            let columns = board::list_columns(s, project)?;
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
                       case-insensitive names), priority and query (words that must all appear in the title or \
                       description, ignoring case and accents). Returns each task's id, title, column \
                       {id, name}, type {id, name, color} or null, source, assignees [{id, name}], start and \
                       due dates, priority, custom field values by field name, 1-based position in its column and the \
                       first 200 characters of its description (use board_get_task for the full markdown). \
                       Returns at most `limit` tasks (default 50, max 200) and says how many matched and were \
                       omitted. Tasks in the trash are not included (see board_list_trash).",
        annotations(read_only_hint = true)
    )]
    async fn board_list_tasks(&self, Parameters(p): Parameters<ListTasksParams>) -> CallToolResult {
        self.run(move |s| {
            let project = p.project.as_deref();
            let limit = p
                .limit
                .map_or(DEFAULT_LIMIT, |l| (l as usize).clamp(1, MAX_LIMIT));
            let filter = TaskFilter {
                column: p.column,
                assignee: p.assignee,
                task_type: p.task_type,
                priority: p.priority,
                text: p.query,
                limit: None,
                projects: Vec::new(),
            };
            let matched = board::list_tasks(s, project, &filter)?;
            let positions = positions(s, project)?;
            let fields = board::list_fields(s, project, false)?;
            let tasks: Vec<TaskSummary> = matched
                .iter()
                .take(limit)
                .map(|t| with_position(TaskSummary::new(t, &fields), &positions, &t.id))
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
                       source, assignees, start and due dates, custom field values by field name, 1-based \
                       position in its column, whether it is in the trash, and created/updated times (UTC). The \
                       task can be given by id or by exact title (case-insensitive); tasks in the trash can be \
                       fetched too. Its timeline is listed by board_list_task_updates.",
        annotations(read_only_hint = true)
    )]
    async fn board_get_task(&self, Parameters(p): Parameters<TaskParams>) -> CallToolResult {
        self.run(move |s| {
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let project = project.as_deref();
            let task = resolve_task_any(s, project, &p.task)?;
            full_with_position(s, project, &task)
        })
        .await
    }

    #[tool(
        description = "Create a task. Only `title` is required. It goes to the board the app shows unless \
                       `project` names another: a project's code (e.g. \"WEB\"), id or name (see \
                       board_list_projects). It goes to the \"Pending\" column unless `column` is given, at the \
                       top unless `position` says otherwise. `description` is markdown. `type` and `column` take \
                       ids or case-insensitive names; `assignees` takes names or ids, and a name nobody has yet \
                       creates that person. `start_date` and `due_date` are calendar dates \"YYYY-MM-DD\"; \
                       `priority` is \"urgent\", \"high\", \"medium\" or \"low\". Custom field values are set \
                       afterwards with board_set_field_value. Returns the new task with its id."
    )]
    async fn board_create_task(
        &self,
        Parameters(p): Parameters<CreateTaskParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let project = p.project.as_deref();
            let input = NewTask {
                title: p.title,
                column: p.column,
                task_type: p.task_type,
                source: p.source.unwrap_or_default(),
                description: p.description.unwrap_or_default(),
                source_detail: p.source_detail.unwrap_or_default(),
                assignees: p.assignees.unwrap_or_default(),
                position: position_or(p.position.as_ref(), Position::Top)?,
                start_date: p.start_date,
                due_date: p.due_date,
                priority: p.priority,
            };
            let task = board::create_task(s, project, input)?;
            full_with_position(s, project, &task)
        })
        .await
    }

    #[tool(
        description = "Change a task's fields. Only the fields you pass change; omit the others. `type`: id \
                       or name, \"\" removes the type. `description`: markdown, replaces the whole \
                       description. `assignees`: the complete new list (names or ids; unknown names create \
                       people), [] removes everyone. `priority`: \"urgent\", \"high\", \"medium\", \"low\", \
                       \"\" clears it. `start_date` / `due_date`: \"YYYY-MM-DD\", \"\" clears the date. To change the column or order use board_move_task; for custom fields use \
                       board_set_field_value. Returns the updated task."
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
                && p.source_detail.is_none()
                && p.assignees.is_none()
                && p.start_date.is_none()
                && p.due_date.is_none()
                && p.priority.is_none()
            {
                return Err(ToolError::new(
                    "Nothing to change: pass at least one of title, type, source, description, source_detail, assignees, \
                     start_date, due_date or priority. To move the task use board_move_task; for custom fields \
                     use board_set_field_value.",
                ));
            }
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let project = project.as_deref();
            let patch = TaskPatch {
                title: p.title,
                task_type: p.task_type,
                source: p.source,
                description: p.description,
                source_detail: p.source_detail,
                assignees: p.assignees,
                start_date: p.start_date,
                due_date: p.due_date,
                priority: p.priority,
            };
            let task = board::update_task(s, project, &p.task, patch)?;
            full_with_position(s, project, &task)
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
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let project = project.as_deref();
            let position = position_or(p.position.as_ref(), Position::Top)?;
            let before = board::resolve_task(s, project, &p.task)?;
            let task = board::move_task(s, project, &before.id, p.column.as_deref(), position)?;
            let positions = positions(s, project)?;
            let fields = board::list_fields(s, project, false)?;
            Ok(json!({
                "task": with_position(TaskSummary::new(&task, &fields), &positions, &task.id),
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
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let project = project.as_deref();
            let task = board::delete_task(s, project, &p.task)?;
            let fields = board::list_fields(s, project, false)?;
            Ok(json!({
                "moved_to_trash": TaskSummary::new(&task, &fields),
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
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let project = project.as_deref();
            let found = resolve_task_any(s, project, &p.task)?;
            let task = board::restore_task(s, project, &found.id)?;
            let positions = positions(s, project)?;
            let fields = board::list_fields(s, project, false)?;
            Ok(json!({
                "restored": with_position(TaskSummary::new(&task, &fields), &positions, &task.id),
            }))
        })
        .await
    }

    #[tool(
        description = "List the tasks in the trash, most recently trashed first (trashed_at: when each went \
                       there). Same fields as board_list_tasks. all_projects: true lists the trash of every \
                       board at once, each task with its project (pass that project to board_restore_task or \
                       board_purge_task).",
        annotations(read_only_hint = true)
    )]
    async fn board_list_trash(&self, Parameters(p): Parameters<ListTrashParams>) -> CallToolResult {
        self.run(move |s| {
            let project = p.project.as_deref().filter(|x| !x.trim().is_empty());
            let mut tasks = if p.all_projects.unwrap_or(false) {
                if project.is_some() {
                    return Err(ToolError::new(
                        "Pass either project (one board's trash) or all_projects (every board's), not both.",
                    ));
                }
                let mut all = Vec::new();
                for b in projects::list_projects(s)? {
                    let tag = Ref {
                        id: b.id.clone(),
                        name: b.name.clone(),
                    };
                    match trash_of(s, Some(&b.id), Some(&tag)) {
                        Ok(found) => all.extend(found),
                        // Removed by a sync while we read: nothing of it to list.
                        Err(Error::NotFound {
                            kind: "project", ..
                        }) => {}
                        Err(e) => return Err(e.into()),
                    }
                }
                all
            } else {
                trash_of(s, project, None)?
            };
            tasks.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.task.id.cmp(&b.1.task.id)));
            let tasks: Vec<TrashedOut> = tasks.into_iter().map(|(_, t)| t).collect();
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
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let project = project.as_deref();
            let task = resolve_task_any(s, project, &p.task)?;
            board::purge_task(s, project, &task.id)?;
            Ok(json!({ "purged": { "id": task.id, "title": task.title } }))
        })
        .await
    }

    #[tool(
        description = "Permanently delete every task in the trash. This cannot be undone. Returns how many \
                       tasks were removed.",
        annotations(destructive_hint = true)
    )]
    async fn board_empty_trash(&self, Parameters(p): Parameters<ProjectParams>) -> CallToolResult {
        self.run(move |s| {
            Ok(json!({ "purged_count": board::empty_trash(s, p.project.as_deref())? }))
        })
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
            let project = p.project.as_deref();
            let position = p.position.as_ref().map(PositionArg::to_core).transpose()?;
            let column = board::create_column(s, project, &p.name, p.color.as_deref(), position)?;
            column_out(s, project, &column.id)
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
            let project = p.project.as_deref();
            let column = board::rename_column(s, project, &p.column, &p.new_name)?;
            column_out(s, project, &column.id)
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
            let project = p.project.as_deref();
            let column = board::move_column(s, project, &p.column, p.position.to_core()?)?;
            column_out(s, project, &column.id)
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
            let project = p.project.as_deref();
            let column = board::set_column_color(s, project, &p.column, &p.color)?;
            column_out(s, project, &column.id)
        })
        .await
    }

    #[tool(
        description = "Mark a column as holding finished tasks (`done: true`) or not. Tasks in a done column \
                       get no due-date reminders and are left out of board_list_due. The default \"Done\" \
                       column starts done; any number of columns may be. Returns the column."
    )]
    async fn board_set_column_done(
        &self,
        Parameters(p): Parameters<SetColumnDoneParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let project = p.project.as_deref();
            let column = board::set_column_done(s, project, &p.column, p.done)?;
            column_out(s, project, &column.id)
        })
        .await
    }

    #[tool(
        description = "List the tasks that are due, on every board (the personal one and every project): \
                       overdue, due `today`, and due up to `until` (default: today); `project` narrows it to \
                       one board. Tasks in the trash or in a done column are left out. Ordered by due date, \
                       then board. Each has its id, title, \
                       due and start dates, `when` (overdue, today or upcoming), column {id, name} and \
                       project {id, name}; pass the project to the other board tools to work on a task.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_due(&self, Parameters(p): Parameters<ListDueParams>) -> CallToolResult {
        self.run(move |s| {
            let until = p.until.as_deref().unwrap_or(p.today.as_str());
            let mut due = board::list_due_tasks(s, &p.today, until)?;
            if let Some(project) = p.project.as_deref() {
                let only = projects::resolve_project(s, project)?.id;
                due.retain(|t| t.project_id == only);
            }
            Ok(json!({
                "count": due.len(),
                "tasks": due.iter().map(DueTaskOut::from).collect::<Vec<_>>(),
            }))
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
            let project = p.project.as_deref();
            let column = board::resolve_column(s, project, &p.column)?;
            let target = p
                .move_tasks_to
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| board::resolve_column(s, project, t))
                .transpose()?;
            board::delete_column(
                s,
                project,
                &column.id,
                target.as_ref().map(|t| t.id.as_str()),
            )?;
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
    async fn board_list_types(&self, Parameters(p): Parameters<ProjectParams>) -> CallToolResult {
        self.run(move |s| {
            let types: Vec<TypeOut> = board::list_types(s, p.project.as_deref())?
                .iter()
                .map(TypeOut::from)
                .collect();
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
            let t = board::create_type(s, p.project.as_deref(), &p.name, p.color.as_deref())?;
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
            let t = board::update_type(
                s,
                p.project.as_deref(),
                &p.task_type,
                p.new_name.as_deref(),
                p.color.as_deref(),
            )?;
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
            let project = p.project.as_deref();
            let t = board::resolve_type(s, project, &p.task_type)?;
            let affected = board::delete_type(s, project, &t.id)?;
            Ok(json!({
                "deleted": TypeOut::from(&t),
                "tasks_left_without_type": affected,
            }))
        })
        .await
    }

    #[tool(
        description = "List the people known to the board, with id and name, alphabetically, how many live \
                       tasks each is assigned to, and whether they are a member of the project. On a project, \
                       tasks can only be assigned to its members (invite someone in the app first); on the \
                       personal board, assigning a new name in board_create_task or board_update_task creates \
                       a person.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_people(&self, Parameters(p): Parameters<ProjectParams>) -> CallToolResult {
        self.run(move |s| {
            let project = p.project.as_deref();
            let people = board::list_people(s, project)?;
            let mut counts: HashMap<String, usize> = HashMap::new();
            for t in board::list_tasks(s, project, &TaskFilter::default())? {
                for a in t.assignees {
                    *counts.entry(a.id).or_default() += 1;
                }
            }
            let out: Vec<_> = people_out(&people)
                .into_iter()
                .map(|p| {
                    let n = counts.get(&p.id).copied().unwrap_or(0);
                    let member = people.iter().any(|q| q.id == p.id && q.member);
                    json!({ "id": p.id, "name": p.name, "assigned_tasks": n, "member": member })
                })
                .collect();
            Ok(json!({ "people": out }))
        })
        .await
    }

    #[tool(
        description = "List a task's updates: its timeline of what happened and when, newest first. Each has \
                       an id, `at` (when it happened, UTC), the text and its author (for updates added \
                       here, the name of the AI app that added them, e.g. \"Claude\"). The app also records \
                       every move of the task to another column there: those entries carry `column_change` \
                       ({from, to}: the columns' names then) and cannot be edited. \
                       The task can be given by id or exact title (case-insensitive).",
        annotations(read_only_hint = true)
    )]
    async fn board_list_task_updates(
        &self,
        Parameters(p): Parameters<TaskParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let project = project.as_deref();
            let task = resolve_task_any(s, project, &p.task)?;
            let updates: Vec<UpdateOut> = board::list_task_updates(s, project, &task.id)?
                .iter()
                .map(UpdateOut::from)
                .collect();
            Ok(json!({
                "task": { "id": task.id, "title": task.title },
                "count": updates.len(),
                "updates": updates,
            }))
        })
        .await
    }

    #[tool(
        description = "Add an update to a task's timeline: what happened (plain text) and when (`at`, ISO \
                       8601: a date \"2026-03-14\" or a date and time \"2026-03-14T09:30+07:00\"; default now). \
                       Use it for progress notes, decisions and events, rather than rewriting the description. \
                       The update is signed with your app's name (e.g. \"Claude\", \"Cursor\"). Not on a task \
                       in the trash. Returns the update."
    )]
    async fn board_add_task_update(
        &self,
        Parameters(p): Parameters<AddTaskUpdateParams>,
        peer: Peer<RoleServer>,
    ) -> CallToolResult {
        let author = client::author(&peer);
        self.run(move |s| {
            let at = p.at.as_deref().map(parse_when).transpose()?;
            let input = NewTaskUpdate {
                at,
                text: p.text,
                author,
            };
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let update = board::add_task_update(s, project.as_deref(), &p.task, input)?;
            Ok(UpdateOut::from(&update))
        })
        .await
    }

    #[tool(
        description = "List the board's custom fields (task properties the user added, as in Notion), in \
                       order: id, name, kind (text, number, select, multi_select, date, checkbox, url), the \
                       options of select and multi_select fields, and whether the app shows it on task cards. \
                       Tasks show their values by field name in `fields`; set them with board_set_field_value.",
        annotations(read_only_hint = true)
    )]
    async fn board_list_fields(&self, Parameters(p): Parameters<ProjectParams>) -> CallToolResult {
        self.run(move |s| {
            let fields: Vec<FieldOut> = board::list_fields(s, p.project.as_deref(), false)?
                .iter()
                .map(FieldOut::from)
                .collect();
            Ok(json!({ "fields": fields }))
        })
        .await
    }

    #[tool(
        description = "Add a custom field to the board, at the end of its fields. `kind`: text, number, \
                       select, multi_select, date, checkbox or url (it can't be changed later). `options`: the \
                       choices of a select or multi_select field, by name. Field names are unique on a board, \
                       ignoring case; a board has at most 50 fields. Returns the field."
    )]
    async fn board_create_field(
        &self,
        Parameters(p): Parameters<CreateFieldParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let kind: FieldKind = p.kind.parse()?;
            let options = p
                .options
                .unwrap_or_default()
                .into_iter()
                .map(|name| FieldOptionInput {
                    name,
                    ..FieldOptionInput::default()
                })
                .collect();
            let field = board::create_field(s, p.project.as_deref(), &p.name, kind, options)?;
            Ok(FieldOut::from(&field))
        })
        .await
    }

    #[tool(
        description = "Set a task's value of a custom field (field and select options by name or id; see \
                       board_list_fields). `value` by the field's kind: a string for text and url, a number, \
                       \"YYYY-MM-DD\" for a date, true or false for a checkbox, an option name for select, a \
                       list of option names for multi_select (it replaces the list); null clears it. A wrong \
                       option is an error that lists the valid ones. Returns the task with its field values by \
                       field name."
    )]
    async fn board_set_field_value(
        &self,
        Parameters(p): Parameters<SetFieldValueParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let project = task_project(s, p.project.as_deref(), &p.task)?;
            let project = project.as_deref();
            let task = board::set_field_value(s, project, &p.task, &p.field, p.value)?;
            full_with_position(s, project, &task)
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
/// `project`'s trash, each task with when it went there (ms: the stamp of its `deleted` flag, else `updated_at`) and
/// tagged with its board when `tag` is given.
fn trash_of(
    s: &Store,
    project: Option<&str>,
    tag: Option<&Ref>,
) -> Result<Vec<(i64, TrashedOut)>, Error> {
    let fields = board::list_fields(s, project, false)?;
    let at = board::trashed_at(s, project)?;
    Ok(board::list_trash(s, project)?
        .iter()
        .map(|t| {
            let ms = at.get(&t.id).copied().unwrap_or(t.updated_at);
            let out = TrashedOut {
                task: TaskSummary::new(t, &fields),
                trashed_at: iso_utc(ms),
                project: tag.cloned(),
            };
            (ms, out)
        })
        .collect())
}

fn column_out(s: &Store, project: Option<&str>, id: &str) -> Result<ColumnOut, ToolError> {
    let columns = board::list_columns(s, project)?;
    columns
        .iter()
        .enumerate()
        .find(|(_, c)| c.id == id)
        .map(|(i, c)| ColumnOut::new(c, i))
        .ok_or_else(|| ToolError::new(format!("Column {id} disappeared; call board_list_columns.")))
}

/// 1-based position of every live task in its column.
fn positions(s: &Store, project: Option<&str>) -> Result<HashMap<String, usize>, ToolError> {
    let mut out = HashMap::new();
    let mut column = String::new();
    let mut index = 0;
    for t in board::list_tasks(s, project, &TaskFilter::default())? {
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

fn full_with_position(
    s: &Store,
    project: Option<&str>,
    task: &Task,
) -> Result<TaskFull, ToolError> {
    let fields: Vec<Field> = board::list_fields(s, project, false)?;
    let mut out = TaskFull::new(task, &fields);
    if !task.deleted {
        out.position = positions(s, project)?.get(&task.id).copied();
    }
    Ok(out)
}

/// The board a tool works on for a task: the one asked for, else the board whose code the task's code starts with
/// (`WEB-11`; D119), else none (the app's board).
fn task_project(s: &Store, project: Option<&str>, task: &str) -> Result<Option<String>, ToolError> {
    match project {
        Some(p) => Ok(Some(p.to_string())),
        None => Ok(board::project_of_task_code(s, task)?),
    }
}

/// A task by id, or by exact title among live tasks and then among tasks in the trash (core only matches
/// titles of live tasks).
fn resolve_task_any(s: &Store, project: Option<&str>, key: &str) -> Result<Task, ToolError> {
    let not_found = match board::resolve_task(s, project, key) {
        Err(e @ Error::NotFound { kind: "task", .. }) => e,
        other => return other.map_err(Into::into),
    };
    let k = name_key(key);
    let mut hits: Vec<Task> = board::list_trash(s, project)?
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
