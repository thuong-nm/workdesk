//! Board module commands — one-line wrappers over `workdesk_core::board` (contract: docs/ipc.md). They work on the
//! current project's board (`projects_set_current`), unless a command takes a `project` (id, code or name) and is
//! given one: My Board shows the tasks of every board, and acts on a project's task without switching boards. They
//! are `async` so Tauri runs them off the main (UI) thread.

use serde::{Deserialize, Serialize};
use tauri::State;
use workdesk_core::board::{
    self, Column, Field, FieldKind, FieldOptionInput, FieldPatch, FieldValue, NewTask,
    NewTaskUpdate, Person, Position, Task, TaskFilter, TaskPatch, TaskType, TaskUpdate,
    TaskUpdatePatch,
};
use workdesk_core::projects;
use workdesk_core::sync::Role;
use workdesk_core::{Error, Store};

use crate::error::CmdResult;
use crate::state::AppState;

/// `NewField` of docs/ipc.md. `kind` is read by core, so an unknown kind is an `invalid` error that lists the kinds.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewField {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub options: Vec<FieldOptionInput>,
}

#[tauri::command]
pub async fn board_list_columns(
    state: State<'_, AppState>,
    project: Option<String>,
) -> CmdResult<Vec<Column>> {
    state.with(|s| board::list_columns(s, project.as_deref()))
}

#[tauri::command]
pub async fn board_list_tasks(
    state: State<'_, AppState>,
    filter: Option<TaskFilter>,
) -> CmdResult<Vec<Task>> {
    state.with(|s| board::list_tasks(s, None, &filter.unwrap_or_default()))
}

/// My Board: the live tasks of every board (`filter.projects` narrows it), see [`board::list_all_tasks`].
#[tauri::command]
pub async fn board_list_all_tasks(
    state: State<'_, AppState>,
    filter: Option<TaskFilter>,
) -> CmdResult<Vec<Task>> {
    state.with(|s| board::list_all_tasks(s, &filter.unwrap_or_default()))
}

#[tauri::command]
pub async fn board_get_task(
    state: State<'_, AppState>,
    task: String,
    project: Option<String>,
) -> CmdResult<Task> {
    state.with(|s| board::get_task(s, project.as_deref(), &task))
}

#[tauri::command]
pub async fn board_create_task(state: State<'_, AppState>, input: NewTask) -> CmdResult<Task> {
    state.with(|s| board::create_task(s, None, input))
}

#[tauri::command]
pub async fn board_update_task(
    state: State<'_, AppState>,
    task: String,
    patch: TaskPatch,
    project: Option<String>,
) -> CmdResult<Task> {
    state.with(|s| board::update_task(s, project.as_deref(), &task, patch))
}

#[tauri::command]
pub async fn board_move_task(
    state: State<'_, AppState>,
    task: String,
    column: Option<String>,
    position: Option<Position>,
    project: Option<String>,
) -> CmdResult<Task> {
    state.with(|s| {
        board::move_task(
            s,
            project.as_deref(),
            &task,
            column.as_deref(),
            position.unwrap_or_default(),
        )
    })
}

#[tauri::command]
pub async fn board_delete_task(
    state: State<'_, AppState>,
    task: String,
    project: Option<String>,
) -> CmdResult<Task> {
    state.with(|s| board::delete_task(s, project.as_deref(), &task))
}

// The trash commands take an optional `project` (id or name; omitted = the current board), so the Trash view acts on
// a task of any board without switching boards (docs/ipc.md → Trash).

#[tauri::command]
pub async fn board_restore_task(
    state: State<'_, AppState>,
    task: String,
    project: Option<String>,
) -> CmdResult<Task> {
    state.with(|s| board::restore_task(s, project.as_deref(), &task))
}

#[tauri::command]
pub async fn board_purge_task(
    state: State<'_, AppState>,
    task: String,
    project: Option<String>,
) -> CmdResult<()> {
    state.with(|s| board::purge_task(s, project.as_deref(), &task))
}

#[tauri::command]
pub async fn board_list_trash(state: State<'_, AppState>) -> CmdResult<Vec<Task>> {
    state.with(|s| board::list_trash(s, None))
}

#[tauri::command]
pub async fn board_empty_trash(
    state: State<'_, AppState>,
    project: Option<String>,
) -> CmdResult<usize> {
    state.with(|s| board::empty_trash(s, project.as_deref()))
}

/// `TrashBoard` of docs/ipc.md: the board a trashed task belongs to.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrashBoard {
    pub id: String,
    pub name: String,
    pub personal: bool,
    pub role: Role,
}

/// `TrashedTask` of docs/ipc.md: a task in the trash of any board of the open database.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrashedTask {
    pub task: Task,
    pub board: TrashBoard,
    /// When it was trashed (ms): the stamp of its `deleted` flag ([`board::trashed_at`]), else its `updatedAt`.
    pub trashed_at: i64,
}

#[tauri::command]
pub async fn board_list_trash_all(state: State<'_, AppState>) -> CmdResult<Vec<TrashedTask>> {
    state.with(list_trash_all)
}

/// The trash of every board (personal first, then the projects), newest trashed first.
fn list_trash_all(s: &mut Store) -> workdesk_core::Result<Vec<TrashedTask>> {
    let mut out = Vec::new();
    for_each_board(s, |s, board| {
        let tasks = board::list_trash(s, Some(&board.id))?;
        let at = board::trashed_at(s, Some(&board.id))?;
        out.extend(tasks.into_iter().map(|task| TrashedTask {
            trashed_at: at.get(&task.id).copied().unwrap_or(task.updated_at),
            board: board.clone(),
            task,
        }));
        Ok(())
    })?;
    out.sort_by(|a, b| {
        b.trashed_at
            .cmp(&a.trashed_at)
            .then_with(|| a.task.id.cmp(&b.task.id))
    });
    Ok(out)
}

/// Runs `f` on every board of the open database (personal first, then the projects). A project that disappears
/// while it is read (a sync on another connection removed it) is left out rather than failing the whole list.
fn for_each_board(
    s: &mut Store,
    mut f: impl FnMut(&mut Store, &TrashBoard) -> workdesk_core::Result<()>,
) -> workdesk_core::Result<()> {
    for p in projects::list_projects(s)? {
        let board = TrashBoard {
            id: p.id,
            name: p.name,
            personal: p.personal,
            role: p.role,
        };
        match f(s, &board) {
            Ok(()) => {}
            Err(Error::NotFound {
                kind: "project", ..
            }) => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn board_create_column(
    state: State<'_, AppState>,
    name: String,
    color: Option<String>,
    position: Option<Position>,
) -> CmdResult<Column> {
    state.with(|s| board::create_column(s, None, &name, color.as_deref(), position))
}

#[tauri::command]
pub async fn board_rename_column(
    state: State<'_, AppState>,
    column: String,
    name: String,
) -> CmdResult<Column> {
    state.with(|s| board::rename_column(s, None, &column, &name))
}

#[tauri::command]
pub async fn board_set_column_color(
    state: State<'_, AppState>,
    column: String,
    color: String,
) -> CmdResult<Column> {
    state.with(|s| board::set_column_color(s, None, &column, &color))
}

#[tauri::command]
pub async fn board_set_column_done(
    state: State<'_, AppState>,
    column: String,
    done: bool,
) -> CmdResult<Column> {
    state.with(|s| board::set_column_done(s, None, &column, done))
}

#[tauri::command]
pub async fn board_move_column(
    state: State<'_, AppState>,
    column: String,
    position: Position,
) -> CmdResult<Column> {
    state.with(|s| board::move_column(s, None, &column, position))
}

#[tauri::command]
pub async fn board_delete_column(
    state: State<'_, AppState>,
    column: String,
    move_tasks_to: Option<String>,
) -> CmdResult<()> {
    state.with(|s| board::delete_column(s, None, &column, move_tasks_to.as_deref()))
}

#[tauri::command]
pub async fn board_list_types(
    state: State<'_, AppState>,
    project: Option<String>,
) -> CmdResult<Vec<TaskType>> {
    state.with(|s| board::list_types(s, project.as_deref()))
}

#[tauri::command]
pub async fn board_create_type(
    state: State<'_, AppState>,
    name: String,
    color: Option<String>,
) -> CmdResult<TaskType> {
    state.with(|s| board::create_type(s, None, &name, color.as_deref()))
}

#[tauri::command]
pub async fn board_update_type(
    state: State<'_, AppState>,
    task_type: String,
    name: Option<String>,
    color: Option<String>,
) -> CmdResult<TaskType> {
    state.with(|s| board::update_type(s, None, &task_type, name.as_deref(), color.as_deref()))
}

#[tauri::command]
pub async fn board_delete_type(state: State<'_, AppState>, task_type: String) -> CmdResult<usize> {
    state.with(|s| board::delete_type(s, None, &task_type))
}

#[tauri::command]
pub async fn board_list_people(
    state: State<'_, AppState>,
    project: Option<String>,
) -> CmdResult<Vec<Person>> {
    state.with(|s| board::list_people(s, project.as_deref()))
}

#[tauri::command]
pub async fn board_list_sources(
    state: State<'_, AppState>,
    project: Option<String>,
) -> CmdResult<Vec<String>> {
    state.with(|s| board::list_sources(s, project.as_deref(), 50))
}

/// Moves `task` (of the board `from`, default the current one) to the board `project`.
#[tauri::command]
pub async fn board_move_task_to_project(
    state: State<'_, AppState>,
    task: String,
    project: String,
    from: Option<String>,
) -> CmdResult<Task> {
    state.with_account(|s| board::move_task_to_project(s, from.as_deref(), &task, &project))
}

// ------------------------------------------------------------------------------------------- task updates

#[tauri::command]
pub async fn board_list_task_updates(
    state: State<'_, AppState>,
    task: String,
    project: Option<String>,
) -> CmdResult<Vec<TaskUpdate>> {
    state.with(|s| board::list_task_updates(s, project.as_deref(), &task))
}

#[tauri::command]
pub async fn board_add_task_update(
    state: State<'_, AppState>,
    task: String,
    at: Option<i64>,
    text: String,
    project: Option<String>,
) -> CmdResult<TaskUpdate> {
    let author = state.profiles.author_name().await;
    state.with(|s| {
        board::add_task_update(
            s,
            project.as_deref(),
            &task,
            NewTaskUpdate { at, text, author },
        )
    })
}

#[tauri::command]
pub async fn board_update_task_update(
    state: State<'_, AppState>,
    update: String,
    at: Option<i64>,
    text: Option<String>,
    project: Option<String>,
) -> CmdResult<TaskUpdate> {
    state.with(|s| {
        board::update_task_update(s, project.as_deref(), &update, TaskUpdatePatch { at, text })
    })
}

#[tauri::command]
pub async fn board_delete_task_update(
    state: State<'_, AppState>,
    update: String,
    project: Option<String>,
) -> CmdResult<()> {
    state.with(|s| board::delete_task_update(s, project.as_deref(), &update).map(drop))
}

#[tauri::command]
pub async fn board_restore_task_update(
    state: State<'_, AppState>,
    update: String,
    project: Option<String>,
) -> CmdResult<TaskUpdate> {
    state.with(|s| board::restore_task_update(s, project.as_deref(), &update))
}

// ------------------------------------------------------------------------------------------- custom fields

#[tauri::command]
pub async fn board_list_fields(
    state: State<'_, AppState>,
    include_deleted: Option<bool>,
    project: Option<String>,
) -> CmdResult<Vec<Field>> {
    state.with(|s| board::list_fields(s, project.as_deref(), include_deleted.unwrap_or(false)))
}

#[tauri::command]
pub async fn board_create_field(state: State<'_, AppState>, input: NewField) -> CmdResult<Field> {
    state.with(|s| {
        let kind: FieldKind = input.kind.parse()?;
        board::create_field(s, None, &input.name, kind, input.options)
    })
}

#[tauri::command]
pub async fn board_update_field(
    state: State<'_, AppState>,
    field: String,
    changes: FieldPatch,
) -> CmdResult<Field> {
    state.with(|s| board::update_field(s, None, &field, changes))
}

#[tauri::command]
pub async fn board_move_field(
    state: State<'_, AppState>,
    field: String,
    position: Position,
) -> CmdResult<Field> {
    state.with(|s| board::move_field(s, None, &field, position))
}

#[tauri::command]
pub async fn board_delete_field(state: State<'_, AppState>, field: String) -> CmdResult<Field> {
    state.with(|s| board::delete_field(s, None, &field))
}

#[tauri::command]
pub async fn board_restore_field(
    state: State<'_, AppState>,
    field: String,
    project: Option<String>,
) -> CmdResult<Field> {
    state.with(|s| board::restore_field(s, project.as_deref(), &field))
}

#[tauri::command]
pub async fn board_purge_field(
    state: State<'_, AppState>,
    field: String,
    project: Option<String>,
) -> CmdResult<()> {
    state.with(|s| board::purge_field(s, project.as_deref(), &field))
}

/// `TrashedField` of docs/ipc.md: a custom field in the trash of any board of the open database.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrashedField {
    pub field: Field,
    pub board: TrashBoard,
    /// When it was trashed (ms): the stamp of its `deleted` flag ([`board::fields_trashed_at`]), else its `updatedAt`.
    pub trashed_at: i64,
}

#[tauri::command]
pub async fn board_list_field_trash_all(
    state: State<'_, AppState>,
) -> CmdResult<Vec<TrashedField>> {
    state.with(list_field_trash_all)
}

/// The trashed custom fields of every board, newest trashed first (ties: by field id).
fn list_field_trash_all(s: &mut Store) -> workdesk_core::Result<Vec<TrashedField>> {
    let mut out = Vec::new();
    for_each_board(s, |s, board| {
        let fields = board::list_fields(s, Some(&board.id), true)?;
        let at = board::fields_trashed_at(s, Some(&board.id))?;
        out.extend(
            fields
                .into_iter()
                .filter(|f| f.deleted)
                .map(|field| TrashedField {
                    trashed_at: at.get(&field.id).copied().unwrap_or(field.updated_at),
                    board: board.clone(),
                    field,
                }),
        );
        Ok(())
    })?;
    out.sort_by(|a, b| {
        b.trashed_at
            .cmp(&a.trashed_at)
            .then_with(|| a.field.id.cmp(&b.field.id))
    });
    Ok(out)
}

#[tauri::command]
pub async fn board_set_field_value(
    state: State<'_, AppState>,
    task: String,
    field: String,
    value: Option<FieldValue>,
    project: Option<String>,
) -> CmdResult<FieldValue> {
    state.with(|s| {
        set_field_value(
            s,
            project.as_deref(),
            &task,
            &field,
            value.unwrap_or_default(),
        )
    })
}

/// Sets a task's value of a field of `project`'s board (`None` = the current one) and returns the value as stored
/// (`null` = empty): option names become ids, a checkbox a bool, a number written as text a number.
fn set_field_value(
    s: &mut Store,
    project: Option<&str>,
    task: &str,
    field: &str,
    value: FieldValue,
) -> workdesk_core::Result<FieldValue> {
    let field = board::resolve_field(s, project, field)?;
    let task = board::set_field_value(s, project, task, &field.id, value)?;
    Ok(task.values.get(&field.id).cloned().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_field_value_comes_back_as_stored() {
        let mut s = Store::open_in_memory().unwrap();
        let task = board::create_task(
            &mut s,
            None,
            NewTask {
                title: "Ship".into(),
                ..NewTask::default()
            },
        )
        .unwrap();
        let options = ["Low", "High"]
            .map(|name| FieldOptionInput {
                name: name.into(),
                ..FieldOptionInput::default()
            })
            .to_vec();
        let priority =
            board::create_field(&mut s, None, "Priority", FieldKind::Select, options).unwrap();
        let high = priority.options[1].id.clone();
        assert_eq!(
            set_field_value(&mut s, None, &task.id, &priority.id, json!("high")).unwrap(),
            json!(high)
        );
        let done = board::create_field(&mut s, None, "Done", FieldKind::Checkbox, vec![]).unwrap();
        assert_eq!(
            set_field_value(&mut s, None, &task.id, "done", json!(1)).unwrap(),
            json!(true)
        );
        assert_eq!(
            set_field_value(&mut s, None, &task.id, &done.id, FieldValue::Null).unwrap(),
            FieldValue::Null
        );
        let e = set_field_value(&mut s, None, &task.id, "Priority", json!("Urgent")).unwrap_err();
        assert!(e.to_string().contains("Options: Low, High"), "{e}");
    }

    #[test]
    fn a_new_field_of_an_unknown_kind_is_invalid() {
        let input: NewField =
            serde_json::from_value(json!({ "name": "Size", "kind": "tshirt" })).unwrap();
        let e = input.kind.parse::<FieldKind>().unwrap_err();
        assert_eq!(e.code(), "invalid");
        assert!(e.to_string().contains("multi_select"), "{e}");
        let input: NewField = serde_json::from_value(
            json!({ "name": "Size", "kind": "multi_select", "options": [{ "name": "S", "color": "blue" }] }),
        )
        .unwrap();
        assert_eq!(input.options[0].color.as_deref(), Some("blue"));
    }

    fn task(s: &mut Store, project: Option<&str>, title: &str) -> Task {
        let input = NewTask {
            title: title.into(),
            ..NewTask::default()
        };
        board::create_task(s, project, input).unwrap()
    }

    fn pause() {
        // HLC wall times are in ms: two trashings in the same ms would tie.
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    #[test]
    fn the_trash_of_every_board_comes_together_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open_account(&dir.path().join("workdesk.db"), "ws-personal").unwrap();
        let site = projects::create_project(&mut s, "Website", "WEBSITE", "").unwrap();
        // An account's personal board gets its columns from the first sync.
        board::create_column(&mut s, None, "Pending", None, None).unwrap();
        let old = task(&mut s, None, "Old idea");
        let page = task(&mut s, Some(&site.id), "Landing page");
        task(&mut s, Some(&site.id), "Still live");
        let before = workdesk_core::now_ms();
        board::delete_task(&mut s, None, &old.id).unwrap();
        pause();
        board::delete_task(&mut s, Some(&site.id), &page.id).unwrap();
        pause();
        // A change to a trashed task moves its updatedAt, not the time it was trashed.
        let renamed = board::update_task(
            &mut s,
            None,
            &old.id,
            TaskPatch {
                title: Some("Old idea, renamed".into()),
                ..TaskPatch::default()
            },
        )
        .unwrap();

        let all = list_trash_all(&mut s).unwrap();
        let titles: Vec<&str> = all.iter().map(|t| t.task.title.as_str()).collect();
        assert_eq!(titles, ["Landing page", "Old idea, renamed"]);
        assert_eq!(
            all[0].board,
            TrashBoard {
                id: site.id.clone(),
                name: "Website".into(),
                personal: false,
                role: Role::Owner,
            }
        );
        assert!(all[1].board.personal);
        assert_eq!(all[1].board.id, "ws-personal");
        assert!(before <= all[1].trashed_at && all[1].trashed_at < all[0].trashed_at);
        assert!(all[1].trashed_at < renamed.updated_at);

        let json = serde_json::to_value(&all[0]).unwrap();
        assert_eq!(json["task"]["title"], "Landing page");
        assert_eq!(json["board"]["role"], "owner");
        assert!(json["trashedAt"].is_i64());
    }

    #[test]
    fn trash_actions_reach_another_board_without_switching() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open_account(&dir.path().join("workdesk.db"), "ws-personal").unwrap();
        let site = projects::create_project(&mut s, "Website", "WEBSITE", "").unwrap();
        let [a, b, c] = ["A", "B", "C"].map(|title| task(&mut s, Some(&site.id), title).id);
        for t in [&a, &b, &c] {
            board::delete_task(&mut s, Some(&site.id), t).unwrap();
        }
        // Without `project`: the current board (personal), as before.
        let e = board::restore_task(&mut s, None, &a).unwrap_err();
        assert_eq!(e.code(), "invalid", "{e}");
        assert_eq!(
            board::restore_task(&mut s, Some(&site.id), &a)
                .unwrap()
                .title,
            "A"
        );
        board::purge_task(&mut s, Some(&site.id), &b).unwrap();
        assert_eq!(board::empty_trash(&mut s, None).unwrap(), 0);
        assert_eq!(board::empty_trash(&mut s, Some(&site.id)).unwrap(), 1);
        assert!(list_trash_all(&mut s).unwrap().is_empty());
        assert_eq!(projects::current_project(&s).unwrap().id, "ws-personal");
    }

    #[test]
    fn trashed_fields_of_every_board_come_together_and_go_for_good() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open_account(&dir.path().join("workdesk.db"), "ws-personal").unwrap();
        let site = projects::create_project(&mut s, "Website", "WEBSITE", "").unwrap();
        let mine = board::create_field(&mut s, None, "Mood", FieldKind::Text, vec![]).unwrap();
        board::create_field(&mut s, None, "Still here", FieldKind::Text, vec![]).unwrap();
        let theirs =
            board::create_field(&mut s, Some(&site.id), "Points", FieldKind::Number, vec![])
                .unwrap();
        board::delete_field(&mut s, None, &mine.id).unwrap();
        pause();
        board::delete_field(&mut s, Some(&site.id), &theirs.id).unwrap();

        let all = list_field_trash_all(&mut s).unwrap();
        let names: Vec<&str> = all.iter().map(|t| t.field.name.as_str()).collect();
        assert_eq!(names, ["Points", "Mood"]);
        assert_eq!(all[0].board.id, site.id);
        assert!(all[1].board.personal);
        assert!(all[1].trashed_at < all[0].trashed_at);
        let json = serde_json::to_value(&all[0]).unwrap();
        assert_eq!(json["field"]["name"], "Points");
        assert!(json["trashedAt"].is_i64());

        // Restore and purge reach the project's board without switching to it.
        board::restore_field(&mut s, Some(&site.id), &theirs.id).unwrap();
        board::purge_field(&mut s, None, &mine.id).unwrap();
        assert!(list_field_trash_all(&mut s).unwrap().is_empty());
        assert_eq!(projects::current_project(&s).unwrap().id, "ws-personal");
    }

    #[test]
    fn the_local_profile_lists_its_one_board() {
        let mut s = Store::open_in_memory().unwrap();
        let t = task(&mut s, None, "Draft");
        board::delete_task(&mut s, None, &t.id).unwrap();
        let all = list_trash_all(&mut s).unwrap();
        assert_eq!(all.len(), 1);
        assert!(all[0].board.personal);
        assert_eq!(all[0].board.role, Role::Owner);
        assert!(all[0].trashed_at >= t.created_at);
    }
}
