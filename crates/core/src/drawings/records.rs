use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use unicode_normalization::UnicodeNormalization;

use super::elements::{list_live, purge_erased};
use super::{
    Drawing, DrawingContent, DrawingFilter, DrawingPatch, NewDrawing, MAX_TITLE_CHARS, UNTITLED,
};
use crate::search::{self, ObjectKind};
use crate::text::{collapse_spaces, name_key};
use crate::{now_ms, Error, Result, Store};

const SELECT: &str = "SELECT d.id, d.title, d.pinned, d.created_at, d.updated_at, d.deleted,
    (SELECT count(*) FROM drawing_elements e WHERE e.drawing_id = d.id AND e.deleted = 0)
    FROM drawings d";

/// Live drawings: pinned first, then most recently changed.
const LIVE_ORDER: &str = "ORDER BY d.pinned DESC, d.updated_at DESC, d.id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Drawing> {
    Ok(Drawing {
        id: r.get(0)?,
        title: r.get(1)?,
        pinned: r.get::<_, i64>(2)? != 0,
        created_at: r.get(3)?,
        updated_at: r.get(4)?,
        deleted: r.get::<_, i64>(5)? != 0,
        element_count: usize::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
    })
}

pub(super) fn load(conn: &Connection, ws: &str, id: &str) -> Result<Option<Drawing>> {
    Ok(conn
        .prepare_cached(&format!("{SELECT} WHERE d.id = ?1 AND d.workspace_id = ?2"))?
        .query_row(params![id, ws], row)
        .optional()?)
}

/// Finds a drawing by id (trashed ones included) or by exact, case-insensitive title (live drawings only).
pub(crate) fn resolve(conn: &Connection, ws: &str, key: &str) -> Result<Drawing> {
    let key = key.trim();
    if let Some(d) = load(conn, ws, key)? {
        return Ok(d);
    }
    // Titles are stored in NFC.
    let k = name_key(&key.nfc().collect::<String>());
    let mut matches: Vec<(String, String)> = Vec::new();
    let mut titles: Vec<String> = Vec::new();
    {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT d.id, d.title FROM drawings d WHERE d.workspace_id = ?1 AND d.deleted = 0 {LIVE_ORDER}"
        ))?;
        let rows = stmt.query_map([ws], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for item in rows {
            let (id, title) = item?;
            if name_key(&title) == k {
                matches.push((id, title));
            } else if titles.len() < 20 {
                titles.push(title);
            }
        }
    }
    match matches.as_slice() {
        [] => Err(Error::not_found("drawing", key, titles)),
        [(id, _)] => {
            load(conn, ws, id)?.ok_or_else(|| Error::not_found("drawing", key, Vec::new()))
        }
        _ => Err(Error::Ambiguous {
            kind: "drawing",
            query: key.to_string(),
            candidates: matches
                .iter()
                .map(|(id, title)| format!("\"{title}\" ({id})"))
                .collect(),
        }),
    }
}

/// A drawing by id (also in the trash) or exact title (case-insensitive, live drawings only).
pub fn resolve_drawing(store: &Store, key: &str) -> Result<Drawing> {
    resolve(store.conn(), store.workspace_id(), key)
}

/// A drawing and its live elements, bottom first. A drawing in the trash comes back with `deleted: true`.
pub fn get_drawing(store: &Store, key: &str) -> Result<DrawingContent> {
    let drawing = resolve_drawing(store, key)?;
    let elements = list_live(store.conn(), &drawing.id)?;
    Ok(DrawingContent { drawing, elements })
}

/// [`get_drawing`] for the editor: first purges the elements erased more than
/// [`super::ERASED_KEPT_MS`] ago (D107).
pub fn open_drawing(store: &mut Store, key: &str) -> Result<DrawingContent> {
    let ws = store.workspace_id().to_string();
    store.write(|tx| {
        let d = resolve(tx, &ws, key)?;
        purge_erased(tx, &d.id, now_ms())
    })?;
    get_drawing(store, key)
}

/// Live drawings, pinned first, then most recently changed first; `filter.text` keeps the drawings whose title or
/// text contains every word of it (ignoring case and accents).
pub fn list_drawings(store: &Store, filter: &DrawingFilter) -> Result<Vec<Drawing>> {
    let conn = store.conn();
    let ws = store.workspace_id();
    let matching: Option<HashSet<String>> = match filter.text.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => Some(
            search::matching_ids(conn, ws, ObjectKind::Drawing, text)?
                .into_iter()
                .collect(),
        ),
        _ => None,
    };
    if matching.as_ref().is_some_and(HashSet::is_empty) || filter.limit == Some(0) {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE d.workspace_id = ?1 AND d.deleted = 0 {LIVE_ORDER}"
    ))?;
    let mut out = Vec::new();
    for item in stmt.query_map([ws], row)? {
        let d = item?;
        if matching.as_ref().is_some_and(|m| !m.contains(&d.id)) {
            continue;
        }
        out.push(d);
        if filter.limit.is_some_and(|l| out.len() >= l) {
            break;
        }
    }
    Ok(out)
}

/// Drawings in the trash, most recently deleted first.
pub fn list_drawing_trash(store: &Store) -> Result<Vec<Drawing>> {
    let mut stmt = store.conn().prepare_cached(&format!(
        "{SELECT} WHERE d.workspace_id = ?1 AND d.deleted = 1 ORDER BY d.updated_at DESC, d.id"
    ))?;
    let rows = stmt.query_map([store.workspace_id()], row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// A title as stored: NFC, control characters and line breaks turned into spaces, runs of spaces collapsed,
/// trimmed; `None` when it is empty.
fn checked_title(title: &str) -> Result<Option<String>> {
    let spaced: String = title
        .nfc()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let title = collapse_spaces(&spaced);
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(Error::Invalid(format!(
            "Drawing titles can be at most {MAX_TITLE_CHARS} characters; write the rest on the drawing itself."
        )));
    }
    Ok((!title.is_empty()).then_some(title))
}

/// Creates an empty drawing. The title is cleaned like a note's (one line, spaces collapsed); an empty one becomes
/// [`UNTITLED`].
pub fn create_drawing(store: &mut Store, input: NewDrawing) -> Result<Drawing> {
    let title = checked_title(input.title.as_deref().unwrap_or_default())?
        .unwrap_or_else(|| UNTITLED.to_string());
    let ws = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let id = crate::new_id();
        tx.execute(
            "INSERT INTO drawings (id, workspace_id, created_at, updated_at, title, pinned)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5)",
            params![
                id,
                ws,
                now_ms(),
                title,
                i64::from(input.pinned.unwrap_or(false))
            ],
        )?;
        Ok(id)
    })?;
    resolve_drawing(store, &id)
}

/// Changes the title or the pin. `updated_at` moves when the title changes, not for pinning alone. A patch that
/// changes nothing writes nothing.
pub fn update_drawing(store: &mut Store, drawing: &str, patch: DrawingPatch) -> Result<Drawing> {
    let ws = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let d = resolve(tx, &ws, drawing)?;
        let title = match patch.title.as_deref() {
            Some(t) => checked_title(t)?
                .ok_or_else(|| Error::Invalid("A drawing needs a title.".into()))?,
            None => d.title.clone(),
        };
        let pinned = patch.pinned.unwrap_or(d.pinned);
        if title == d.title && pinned == d.pinned {
            return Ok(d.id);
        }
        let updated_at = if title == d.title {
            d.updated_at
        } else {
            now_ms()
        };
        tx.execute(
            "UPDATE drawings SET title = ?2, pinned = ?3, updated_at = ?4 WHERE id = ?1",
            params![d.id, title, i64::from(pinned), updated_at],
        )?;
        Ok(d.id)
    })?;
    resolve_drawing(store, &id)
}

/// Moves a drawing to the trash (one already there is left alone). Its elements stay as they are.
pub fn delete_drawing(store: &mut Store, drawing: &str) -> Result<Drawing> {
    set_trashed(store, drawing, true)
}

/// Takes a drawing out of the trash.
pub fn restore_drawing(store: &mut Store, drawing: &str) -> Result<Drawing> {
    set_trashed(store, drawing, false)
}

fn set_trashed(store: &mut Store, drawing: &str, trashed: bool) -> Result<Drawing> {
    let ws = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let d = resolve(tx, &ws, drawing)?;
        if d.deleted != trashed {
            tx.execute(
                "UPDATE drawings SET deleted = ?2, updated_at = ?3 WHERE id = ?1",
                params![d.id, i64::from(trashed), now_ms()],
            )?;
        }
        Ok(d.id)
    })?;
    resolve_drawing(store, &id)
}

/// Permanently deletes a drawing that is in the trash, with its elements (each recorded as a purge for sync).
pub fn purge_drawing(store: &mut Store, drawing: &str) -> Result<()> {
    let ws = store.workspace_id().to_string();
    store.write(|tx| {
        let d = resolve(tx, &ws, drawing)?;
        if !d.deleted {
            return Err(Error::Invalid(format!(
                "\"{}\" is not in the trash. Delete it first; only drawings in the trash can be deleted for good.",
                d.title
            )));
        }
        tx.execute("DELETE FROM drawings WHERE id = ?1", [&d.id])?;
        Ok(())
    })
}

/// Permanently deletes every drawing in the trash, with their elements; returns how many drawings were removed.
pub fn empty_drawing_trash(store: &mut Store) -> Result<usize> {
    let ws = store.workspace_id().to_string();
    store.write(|tx| {
        Ok(tx.execute(
            "DELETE FROM drawings WHERE workspace_id = ?1 AND deleted = 1",
            [&ws],
        )?)
    })
}
