//! The Notes module: Markdown documents, each with a one-line title (like a file name) and a Markdown body.
//!
//! Functions take a "reference" string wherever a note is named: its id, or its exact title (case-insensitive,
//! live notes only). The UI passes ids; Claude (MCP) can pass titles. Deleting a note moves it to the trash
//! ([`delete_note`], [`restore_note`]); only [`purge_note`] and [`empty_note_trash`] delete for good. Notes are
//! synced (entity `notes`, `docs/sync-protocol.md`), found by [`crate::search`], and can be exported to and
//! imported from `.md` files ([`files`]).

mod files;
mod records;

use serde::{Deserialize, Serialize};

pub use files::{
    export_note, import_notes, note_file_name, note_from_markdown, MAX_FILE_NAME_BYTES,
    MAX_FILE_NAME_CHARS,
};
pub use records::{
    create_note, create_notes, delete_note, empty_note_trash, get_note, list_note_trash,
    list_notes, purge_note, resolve_note, restore_note, update_note,
};

/// The title a note gets when none is given.
pub const UNTITLED: &str = "Untitled";

/// Longest title, in characters.
pub const MAX_TITLE_CHARS: usize = 500;

/// Largest body, in bytes of UTF-8 (1 MiB). A note's sync record must fit in one push request (4 MiB of JSON).
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    /// One line.
    pub title: String,
    /// Markdown, `\n` line endings.
    pub body: String,
    /// Pinned notes are listed first.
    pub pinned: bool,
    pub created_at: i64,
    /// When the title or the body last changed (pinning doesn't count); when it was trashed or restored.
    pub updated_at: i64,
    /// In the trash.
    pub deleted: bool,
}

/// A new note. Everything is optional: no title = [`UNTITLED`], no body = empty, not pinned.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewNote {
    pub title: Option<String>,
    /// Markdown.
    pub body: Option<String>,
    pub pinned: Option<bool>,
}

/// A partial update: `None` leaves a field as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotePatch {
    /// Must not be empty.
    pub title: Option<String>,
    /// Replaces the whole body.
    pub body: Option<String>,
    pub pinned: Option<bool>,
}

/// Filters for [`list_notes`]; empty = every live note.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteFilter {
    /// Words that must all appear in the title or the body (accent- and case-insensitive).
    pub text: Option<String>,
    pub limit: Option<usize>,
}

#[cfg(test)]
mod tests;
