use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use unicode_normalization::UnicodeNormalization;

use super::{NewNote, Note, NoteFilter, NotePatch, MAX_BODY_BYTES, MAX_TITLE_CHARS, UNTITLED};
use crate::search::{self, ObjectKind};
use crate::text::{collapse_spaces, name_key};
use crate::{now_ms, Error, Result, Store};

const SELECT: &str = "SELECT id, title, body, pinned, created_at, updated_at, deleted FROM notes";

/// Live notes: pinned first, then most recently changed.
const LIVE_ORDER: &str = "ORDER BY pinned DESC, updated_at DESC, id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: r.get(0)?,
        title: r.get(1)?,
        body: r.get(2)?,
        pinned: r.get::<_, i64>(3)? != 0,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
        deleted: r.get::<_, i64>(6)? != 0,
    })
}

fn load(conn: &Connection, ws: &str, id: &str) -> Result<Option<Note>> {
    Ok(conn
        .prepare_cached(&format!("{SELECT} WHERE id = ?1 AND workspace_id = ?2"))?
        .query_row(params![id, ws], row)
        .optional()?)
}

/// Finds a note by id (trashed ones included) or by exact, case-insensitive title (live notes only).
pub(crate) fn resolve(conn: &Connection, ws: &str, key: &str) -> Result<Note> {
    let key = key.trim();
    if let Some(n) = load(conn, ws, key)? {
        return Ok(n);
    }
    // Titles are stored in NFC.
    let k = name_key(&key.nfc().collect::<String>());
    let mut matches: Vec<(String, String)> = Vec::new();
    {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT id, title FROM notes WHERE workspace_id = ?1 AND deleted = 0 {LIVE_ORDER}"
        ))?;
        let rows = stmt.query_map([ws], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for item in rows {
            let (id, title) = item?;
            if name_key(&title) == k {
                matches.push((id, title));
            }
        }
    }
    match matches.as_slice() {
        [] => Err(Error::not_found("note", key, Vec::new())),
        [(id, _)] => load(conn, ws, id)?.ok_or_else(|| Error::not_found("note", key, Vec::new())),
        _ => Err(Error::Ambiguous {
            kind: "note",
            query: key.to_string(),
            candidates: matches
                .iter()
                .map(|(id, title)| format!("\"{title}\" ({id})"))
                .collect(),
        }),
    }
}

/// A note by id (also in the trash) or exact title (case-insensitive, live notes only).
pub fn resolve_note(store: &Store, key: &str) -> Result<Note> {
    resolve(store.conn(), store.workspace_id(), key)
}

/// A note by id or exact title; a note in the trash comes back with `deleted: true`.
pub fn get_note(store: &Store, key: &str) -> Result<Note> {
    resolve_note(store, key)
}

/// Live notes, pinned first, then most recently changed first; `filter.text` keeps the notes whose title or body
/// contains every word of it (ignoring case and accents).
pub fn list_notes(store: &Store, filter: &NoteFilter) -> Result<Vec<Note>> {
    let conn = store.conn();
    let ws = store.workspace_id();
    let matching: Option<HashSet<String>> = match filter.text.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => Some(
            search::matching_ids(conn, ws, ObjectKind::Note, text)?
                .into_iter()
                .collect(),
        ),
        _ => None,
    };
    if matching.as_ref().is_some_and(HashSet::is_empty) || filter.limit == Some(0) {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE workspace_id = ?1 AND deleted = 0 {LIVE_ORDER}"
    ))?;
    let mut out = Vec::new();
    for item in stmt.query_map([ws], row)? {
        let n = item?;
        if matching.as_ref().is_some_and(|m| !m.contains(&n.id)) {
            continue;
        }
        out.push(n);
        if filter.limit.is_some_and(|l| out.len() >= l) {
            break;
        }
    }
    Ok(out)
}

/// Notes in the trash, most recently deleted first.
pub fn list_note_trash(store: &Store) -> Result<Vec<Note>> {
    let mut stmt = store.conn().prepare_cached(&format!(
        "{SELECT} WHERE workspace_id = ?1 AND deleted = 1 ORDER BY updated_at DESC, id"
    ))?;
    let rows = stmt.query_map([store.workspace_id()], row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// A title as stored: NFC, control characters and line breaks turned into spaces, runs of spaces collapsed, trimmed.
pub(crate) fn clean_title(title: &str) -> String {
    let spaced: String = title
        .nfc()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    collapse_spaces(&spaced)
}

/// A body as stored: NFC, line endings `\n` (CRLF and lone CR converted), other control characters below U+0020
/// except tab dropped. Those would each take 6 bytes of JSON in a sync record (and U+0000 can't be stored by the
/// server), so a body within [`MAX_BODY_BYTES`] always fits in one push.
pub(crate) fn clean_body(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut chars = body.nfc().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            c if u32::from(c) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// A cleaned title, checked; `None` when it is empty.
fn checked_title(title: &str) -> Result<Option<String>> {
    let title = clean_title(title);
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(Error::Invalid(format!(
            "Note titles can be at most {MAX_TITLE_CHARS} characters; put the rest in the note itself."
        )));
    }
    Ok((!title.is_empty()).then_some(title))
}

pub(crate) fn checked_body(body: &str) -> Result<String> {
    let body = clean_body(body);
    if body.len() > MAX_BODY_BYTES {
        return Err(Error::Invalid(
            "This note is too long to save (over 1 MB). Split it into smaller notes.".into(),
        ));
    }
    Ok(body)
}

/// A new note's values, cleaned and checked.
pub(crate) struct Prepared {
    title: String,
    body: String,
    pinned: bool,
}

pub(crate) fn prepare(input: &NewNote) -> Result<Prepared> {
    Ok(Prepared {
        title: checked_title(input.title.as_deref().unwrap_or_default())?
            .unwrap_or_else(|| UNTITLED.to_string()),
        body: checked_body(input.body.as_deref().unwrap_or_default())?,
        pinned: input.pinned.unwrap_or(false),
    })
}

/// Inserts already checked notes in one transaction; returns them in order.
pub(crate) fn insert_prepared(store: &mut Store, notes: Vec<Prepared>) -> Result<Vec<Note>> {
    let ws = store.workspace_id().to_string();
    let ids = store.write(|tx| {
        let now = now_ms();
        let mut ids = Vec::with_capacity(notes.len());
        for n in notes {
            let id = crate::new_id();
            tx.execute(
                "INSERT INTO notes (id, workspace_id, created_at, updated_at, title, body, pinned)
                 VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6)",
                params![id, ws, now, n.title, n.body, i64::from(n.pinned)],
            )?;
            ids.push(id);
        }
        Ok(ids)
    })?;
    ids.iter().map(|id| resolve_note(store, id)).collect()
}

/// Creates a note. The title is cleaned like a task title (one line, spaces collapsed); an empty one becomes
/// [`UNTITLED`]. The body is Markdown with `\n` line endings.
pub fn create_note(store: &mut Store, input: NewNote) -> Result<Note> {
    let mut created = create_notes(store, vec![input])?;
    Ok(created.remove(0))
}

/// Creates several notes in one transaction: all of them, or none when one is invalid.
pub fn create_notes(store: &mut Store, inputs: Vec<NewNote>) -> Result<Vec<Note>> {
    let prepared = inputs.iter().map(prepare).collect::<Result<Vec<_>>>()?;
    insert_prepared(store, prepared)
}

/// Changes the given fields of a note. `updated_at` moves when the title or the body changes, not for pinning alone
/// (so pinning doesn't reorder notes by date). A patch that changes nothing writes nothing.
pub fn update_note(store: &mut Store, note: &str, patch: NotePatch) -> Result<Note> {
    let ws = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let n = resolve(tx, &ws, note)?;
        let title = match patch.title.as_deref() {
            Some(t) => {
                checked_title(t)?.ok_or_else(|| Error::Invalid("A note needs a title.".into()))?
            }
            None => n.title.clone(),
        };
        let body = match patch.body.as_deref() {
            Some(b) => checked_body(b)?,
            None => n.body.clone(),
        };
        let pinned = patch.pinned.unwrap_or(n.pinned);
        let content_changed = title != n.title || body != n.body;
        if !content_changed && pinned == n.pinned {
            return Ok(n.id);
        }
        let updated_at = if content_changed {
            now_ms()
        } else {
            n.updated_at
        };
        tx.execute(
            "UPDATE notes SET title = ?2, body = ?3, pinned = ?4, updated_at = ?5 WHERE id = ?1",
            params![n.id, title, body, i64::from(pinned), updated_at],
        )?;
        Ok(n.id)
    })?;
    resolve_note(store, &id)
}

/// Moves a note to the trash (a note already there is left alone).
pub fn delete_note(store: &mut Store, note: &str) -> Result<Note> {
    let ws = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let n = resolve(tx, &ws, note)?;
        if !n.deleted {
            tx.execute(
                "UPDATE notes SET deleted = 1, updated_at = ?2 WHERE id = ?1",
                params![n.id, now_ms()],
            )?;
        }
        Ok(n.id)
    })?;
    resolve_note(store, &id)
}

/// Takes a note out of the trash.
pub fn restore_note(store: &mut Store, note: &str) -> Result<Note> {
    let ws = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let n = resolve(tx, &ws, note)?;
        if n.deleted {
            tx.execute(
                "UPDATE notes SET deleted = 0, updated_at = ?2 WHERE id = ?1",
                params![n.id, now_ms()],
            )?;
        }
        Ok(n.id)
    })?;
    resolve_note(store, &id)
}

/// Permanently deletes a note that is in the trash.
pub fn purge_note(store: &mut Store, note: &str) -> Result<()> {
    let ws = store.workspace_id().to_string();
    store.write(|tx| {
        let n = resolve(tx, &ws, note)?;
        if !n.deleted {
            return Err(Error::Invalid(format!(
                "\"{}\" is not in the trash. Delete it first; only notes in the trash can be deleted for good.",
                n.title
            )));
        }
        tx.execute("DELETE FROM notes WHERE id = ?1", [&n.id])?;
        Ok(())
    })
}

/// Permanently deletes every note in the trash; returns how many were removed.
pub fn empty_note_trash(store: &mut Store) -> Result<usize> {
    let ws = store.workspace_id().to_string();
    store.write(|tx| {
        Ok(tx.execute(
            "DELETE FROM notes WHERE workspace_id = ?1 AND deleted = 1",
            [&ws],
        )?)
    })
}
