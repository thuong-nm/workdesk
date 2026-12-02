//! Board module commands — one-line wrappers over `workdesk_core::board` (contract: docs/ipc.md).
//! They are `async` so Tauri runs them off the main (UI) thread.

use tauri::State;
use workdesk_core::board::{
    self, Column, NewTask, Person, Position, Task, TaskFilter, TaskPatch, TaskType,
};

use crate::error::CmdResult;
use crate::state::AppState;

#[tauri::command]
pub async fn board_list_columns(state: State<'_, AppState>) -> CmdResult<Vec<Column>> {
    state.with(|s| board::list_columns(s))
}

#[tauri::command]
pub async fn board_list_tasks(
    state: State<'_, AppState>,
    filter: Option<TaskFilter>,
) -> CmdResult<Vec<Task>> {
    state.with(|s| board::list_tasks(s, &filter.unwrap_or_default()))
}

#[tauri::command]
pub async fn board_get_task(state: State<'_, AppState>, task: String) -> CmdResult<Task> {
    state.with(|s| board::get_task(s, &task))
}

#[tauri::command]
pub async fn board_create_task(state: State<'_, AppState>, input: NewTask) -> CmdResult<Task> {
    state.with(|s| board::create_task(s, input))
}

#[tauri::command]
pub async fn board_update_task(
    state: State<'_, AppState>,
    task: String,
    patch: TaskPatch,
) -> CmdResult<Task> {
    state.with(|s| board::update_task(s, &task, patch))
}

#[tauri::command]
pub async fn board_move_task(
    state: State<'_, AppState>,
    task: String,
    column: Option<String>,
    position: Option<Position>,
) -> CmdResult<Task> {
    state.with(|s| board::move_task(s, &task, column.as_deref(), position.unwrap_or_default()))
}

#[tauri::command]
pub async fn board_delete_task(state: State<'_, AppState>, task: String) -> CmdResult<Task> {
    state.with(|s| board::delete_task(s, &task))
}

#[tauri::command]
pub async fn board_restore_task(state: State<'_, AppState>, task: String) -> CmdResult<Task> {
    state.with(|s| board::restore_task(s, &task))
}

#[tauri::command]
pub async fn board_purge_task(state: State<'_, AppState>, task: String) -> CmdResult<()> {
    state.with(|s| board::purge_task(s, &task))
}

#[tauri::command]
pub async fn board_list_trash(state: State<'_, AppState>) -> CmdResult<Vec<Task>> {
    state.with(|s| board::list_trash(s))
}

#[tauri::command]
pub async fn board_empty_trash(state: State<'_, AppState>) -> CmdResult<usize> {
    state.with(board::empty_trash)
}

#[tauri::command]
pub async fn board_create_column(
    state: State<'_, AppState>,
    name: String,
    color: Option<String>,
    position: Option<Position>,
) -> CmdResult<Column> {
    state.with(|s| board::create_column(s, &name, color.as_deref(), position))
}

#[tauri::command]
pub async fn board_rename_column(
    state: State<'_, AppState>,
    column: String,
    name: String,
) -> CmdResult<Column> {
    state.with(|s| board::rename_column(s, &column, &name))
}

#[tauri::command]
pub async fn board_set_column_color(
    state: State<'_, AppState>,
    column: String,
    color: String,
) -> CmdResult<Column> {
    state.with(|s| board::set_column_color(s, &column, &color))
}

#[tauri::command]
pub async fn board_move_column(
    state: State<'_, AppState>,
    column: String,
    position: Position,
) -> CmdResult<Column> {
    state.with(|s| board::move_column(s, &column, position))
}

#[tauri::command]
pub async fn board_delete_column(
    state: State<'_, AppState>,
    column: String,
    move_tasks_to: Option<String>,
) -> CmdResult<()> {
    state.with(|s| board::delete_column(s, &column, move_tasks_to.as_deref()))
}

#[tauri::command]
pub async fn board_list_types(state: State<'_, AppState>) -> CmdResult<Vec<TaskType>> {
    state.with(|s| board::list_types(s))
}

#[tauri::command]
pub async fn board_create_type(
    state: State<'_, AppState>,
    name: String,
    color: Option<String>,
) -> CmdResult<TaskType> {
    state.with(|s| board::create_type(s, &name, color.as_deref()))
}

#[tauri::command]
pub async fn board_update_type(
    state: State<'_, AppState>,
    task_type: String,
    name: Option<String>,
    color: Option<String>,
) -> CmdResult<TaskType> {
    state.with(|s| board::update_type(s, &task_type, name.as_deref(), color.as_deref()))
}

#[tauri::command]
pub async fn board_delete_type(state: State<'_, AppState>, task_type: String) -> CmdResult<usize> {
    state.with(|s| board::delete_type(s, &task_type))
}

#[tauri::command]
pub async fn board_list_people(state: State<'_, AppState>) -> CmdResult<Vec<Person>> {
    state.with(|s| board::list_people(s))
}

#[tauri::command]
pub async fn board_list_sources(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    state.with(|s| board::list_sources(s, 50))
}
