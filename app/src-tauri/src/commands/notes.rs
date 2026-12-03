//! Notes module commands — one-line wrappers over `workdesk_core::notes` (contract: docs/ipc.md).
//! They are `async` so Tauri runs them off the main (UI) thread. Export and import read and write the files the
//! UI's open / save dialogs (`@tauri-apps/plugin-dialog`) returned.

use std::path::Path;

use tauri::State;
use workdesk_core::notes::{self, NewNote, Note, NoteFilter, NotePatch};

use crate::error::CmdResult;
use crate::state::AppState;

#[tauri::command]
pub async fn notes_list(
    state: State<'_, AppState>,
    filter: Option<NoteFilter>,
) -> CmdResult<Vec<Note>> {
    state.with(|s| notes::list_notes(s, &filter.unwrap_or_default()))
}

#[tauri::command]
pub async fn notes_get(state: State<'_, AppState>, note: String) -> CmdResult<Note> {
    state.with(|s| notes::get_note(s, &note))
}

#[tauri::command]
pub async fn notes_create(state: State<'_, AppState>, input: NewNote) -> CmdResult<Note> {
    state.with(|s| notes::create_note(s, input))
}

#[tauri::command]
pub async fn notes_update(
    state: State<'_, AppState>,
    note: String,
    patch: NotePatch,
) -> CmdResult<Note> {
    state.with(|s| notes::update_note(s, &note, patch))
}

#[tauri::command]
pub async fn notes_delete(state: State<'_, AppState>, note: String) -> CmdResult<Note> {
    state.with(|s| notes::delete_note(s, &note))
}

#[tauri::command]
pub async fn notes_restore(state: State<'_, AppState>, note: String) -> CmdResult<Note> {
    state.with(|s| notes::restore_note(s, &note))
}

#[tauri::command]
pub async fn notes_purge(state: State<'_, AppState>, note: String) -> CmdResult<()> {
    state.with(|s| notes::purge_note(s, &note))
}

#[tauri::command]
pub async fn notes_list_trash(state: State<'_, AppState>) -> CmdResult<Vec<Note>> {
    state.with(|s| notes::list_note_trash(s))
}

#[tauri::command]
pub async fn notes_empty_trash(state: State<'_, AppState>) -> CmdResult<usize> {
    state.with(notes::empty_note_trash)
}

/// Writes the note's body to `path` (UTF-8, LF), replacing the file: the save dialog already asked.
#[tauri::command]
pub async fn notes_export(state: State<'_, AppState>, note: String, path: String) -> CmdResult<()> {
    state.with(|s| notes::export_note(s, &note, Path::new(&path)))
}

/// One note per Markdown file, all or nothing.
#[tauri::command]
pub async fn notes_import(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<Vec<Note>> {
    state.with(|s| notes::import_notes(s, &paths))
}
