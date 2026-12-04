//! `notes_*` tools: the user's notes (Markdown documents with a one-line title) and their trash. Every tool is a thin
//! call into `workdesk_core::notes`; this file only shapes parameters and results for the AI app.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use workdesk_core::notes::{self, NewNote, Note, NoteFilter, NotePatch};
use workdesk_core::text::name_key;
use workdesk_core::{Error, Store};

use crate::output::{NoteFull, NoteSummary};
use crate::{ToolError, WorkdeskServer};

/// Default and maximum `limit` of notes_list.
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 200;

// ---------------------------------------------------------------------------------------------- params

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ListNotesParams {
    /// Search text: every word must appear in the title or the body. Case- and accent-insensitive ("dang" finds
    /// "Đặng"). Omit to list every note.
    pub query: Option<String>,
    /// Most notes to return (default 50, max 200). The result says how many more matched.
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct NoteParams {
    /// The note's id (preferred; from notes_list) or its exact title (case-insensitive).
    pub note: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateNoteParams {
    /// The note's title: one line, like a file name (line breaks become spaces; at most 500 characters).
    pub title: String,
    /// The note's content in Markdown. Default empty.
    pub body: Option<String>,
    /// Pin it, so it is listed first. Default false.
    pub pinned: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateNoteParams {
    /// The note's id (preferred) or its exact title (case-insensitive).
    pub note: String,
    /// New title (one line, not empty). Omit to keep it.
    pub title: Option<String>,
    /// New content in Markdown; replaces the WHOLE body, so include everything to keep. "" empties the note. Omit
    /// to keep it. Can't be combined with `append`.
    pub body: Option<String>,
    /// Markdown to add at the end of the note as a new paragraph (after a blank line), keeping what is there. Use
    /// this rather than `body` to add to a note. Can't be combined with `body`.
    pub append: Option<String>,
    /// true pins the note (listed first), false unpins it. Omit to keep it.
    pub pinned: Option<bool>,
}

// ----------------------------------------------------------------------------------------------- tools

#[tool_router(router = notes_router, vis = "pub(crate)")]
impl WorkdeskServer {
    #[tool(
        description = "List or search the user's notes: pinned notes first, then the most recently changed. \
                       `query` keeps the notes whose title or body contains every word of it, ignoring case and \
                       accents. Returns each note's id, title, whether it is pinned, when it last changed (UTC) \
                       and the first 120 characters of its Markdown body (use notes_get for all of it). Returns \
                       at most `limit` notes (default 50, max 200) and says how many matched and were omitted. \
                       Notes in the trash are not included (see notes_list_trash).",
        annotations(read_only_hint = true)
    )]
    async fn notes_list(&self, Parameters(p): Parameters<ListNotesParams>) -> CallToolResult {
        self.run(move |s| {
            let limit = p
                .limit
                .map_or(DEFAULT_LIMIT, |l| (l as usize).clamp(1, MAX_LIMIT));
            let matched = notes::list_notes(
                s,
                &NoteFilter {
                    text: p.query,
                    limit: None,
                },
            )?;
            let listed: Vec<NoteSummary> =
                matched.iter().take(limit).map(NoteSummary::from).collect();
            let omitted = matched.len() - listed.len();
            let mut out = json!({
                "matched": matched.len(),
                "returned": listed.len(),
                "omitted": omitted,
                "notes": listed,
            });
            if omitted > 0 {
                out["note"] = json!(format!(
                    "{omitted} more note(s) matched. Narrow the query or raise `limit` (max {MAX_LIMIT})."
                ));
            }
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Get one note with its full Markdown body: id, title, body, whether it is pinned, whether \
                       it is in the trash, and created/updated times (UTC). The note can be given by id or by \
                       exact title (case-insensitive); notes in the trash can be fetched too.",
        annotations(read_only_hint = true)
    )]
    async fn notes_get(&self, Parameters(p): Parameters<NoteParams>) -> CallToolResult {
        self.run(move |s| Ok(NoteFull::from(&resolve_note_any(s, &p.note)?)))
            .await
    }

    #[tool(
        description = "Create a note. `title` is one line, like a file name; `body` is the content in Markdown \
                       (default empty); `pinned` lists it first (default false). Titles don't have to be unique, \
                       but a unique one lets the note be named by its title later. A body can be up to 1 MB. \
                       Returns the new note with its id."
    )]
    async fn notes_create(&self, Parameters(p): Parameters<CreateNoteParams>) -> CallToolResult {
        self.run(move |s| {
            let note = notes::create_note(
                s,
                NewNote {
                    title: Some(p.title),
                    body: p.body,
                    pinned: p.pinned,
                },
            )?;
            Ok(NoteFull::from(&note))
        })
        .await
    }

    #[tool(
        description = "Change a note. Only the fields you pass change. `title`: a new one-line title. `body`: \
                       the new Markdown content, replacing the WHOLE body. `append`: Markdown added at the end as \
                       a new paragraph, keeping the rest (use it to add to a note; it can't be combined with \
                       `body`). `pinned`: true pins, false unpins. Returns the updated note with its full body."
    )]
    async fn notes_update(&self, Parameters(p): Parameters<UpdateNoteParams>) -> CallToolResult {
        self.run(move |s| {
            if p.body.is_some() && p.append.is_some() {
                return Err(ToolError::new(
                    "Pass either `body` (replaces the whole note) or `append` (adds to its end), not both.",
                ));
            }
            if p.title.is_none() && p.body.is_none() && p.append.is_none() && p.pinned.is_none() {
                return Err(ToolError::new(
                    "Nothing to change: pass at least one of title, body, append or pinned.",
                ));
            }
            let current = notes::resolve_note(s, &p.note)?;
            let body = match p.append {
                Some(extra) if extra.trim().is_empty() => {
                    return Err(ToolError::new(
                        "`append` is empty: pass the Markdown to add to the end of the note.",
                    ))
                }
                Some(extra) => Some(appended(&current.body, &extra)),
                None => p.body,
            };
            let note = notes::update_note(
                s,
                &current.id,
                NotePatch {
                    title: p.title,
                    body,
                    pinned: p.pinned,
                },
            )?;
            Ok(NoteFull::from(&note))
        })
        .await
    }

    #[tool(
        description = "Delete a note by moving it to the trash (notes_restore brings it back). Returns the \
                       trashed note."
    )]
    async fn notes_delete(&self, Parameters(p): Parameters<NoteParams>) -> CallToolResult {
        self.run(move |s| {
            let note = notes::delete_note(s, &p.note)?;
            Ok(json!({
                "moved_to_trash": NoteSummary::from(&note),
                "hint": "notes_restore brings it back.",
            }))
        })
        .await
    }

    #[tool(
        description = "Take a note out of the trash. The note can be given by id or exact title (see \
                       notes_list_trash). Returns the restored note."
    )]
    async fn notes_restore(&self, Parameters(p): Parameters<NoteParams>) -> CallToolResult {
        self.run(move |s| {
            let found = resolve_note_any(s, &p.note)?;
            let note = notes::restore_note(s, &found.id)?;
            Ok(json!({ "restored": NoteSummary::from(&note) }))
        })
        .await
    }

    #[tool(
        description = "List the notes in the trash, most recently deleted first (updated_at is when they were \
                       deleted). Same fields as notes_list. notes_restore brings one back.",
        annotations(read_only_hint = true)
    )]
    async fn notes_list_trash(&self) -> CallToolResult {
        self.run(|s| {
            let listed: Vec<NoteSummary> = notes::list_note_trash(s)?
                .iter()
                .map(NoteSummary::from)
                .collect();
            Ok(json!({ "count": listed.len(), "notes": listed }))
        })
        .await
    }
}

// --------------------------------------------------------------------------------------------- helpers

/// `extra` as a new paragraph at the end of `body` (just `extra` when the body is empty).
fn appended(body: &str, extra: &str) -> String {
    let kept = body.trim_end();
    if kept.is_empty() {
        extra.to_string()
    } else {
        format!("{kept}\n\n{extra}")
    }
}

/// A note by id, or by exact title among live notes and then among notes in the trash (core only matches titles of
/// live notes).
fn resolve_note_any(s: &Store, key: &str) -> Result<Note, ToolError> {
    let not_found = match notes::resolve_note(s, key) {
        Err(e @ Error::NotFound { .. }) => e,
        other => return other.map_err(Into::into),
    };
    let k = name_key(key);
    let mut hits: Vec<Note> = notes::list_note_trash(s)?
        .into_iter()
        .filter(|n| name_key(&n.title) == k)
        .collect();
    match hits.len() {
        0 => Err(not_found.into()),
        1 => Ok(hits.remove(0)),
        n => Err(ToolError::new(format!(
            "\"{}\" matches {n} notes in the trash: {}. Use the id instead.",
            key.trim(),
            hits.iter()
                .map(|n| format!("\"{}\" ({})", n.title, n.id))
                .collect::<Vec<_>>()
                .join("; ")
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_adds_a_paragraph() {
        assert_eq!(appended("", "- new"), "- new");
        assert_eq!(appended(" \n\n", "- new"), "- new");
        assert_eq!(
            appended("# Log\n- one\n\n\n", "- two"),
            "# Log\n- one\n\n- two"
        );
        assert_eq!(appended("text", "more\n"), "text\n\nmore\n");
    }
}
