//! The one search entry point of the app. It takes the kinds of object to look for, so new modules
//! (notes, …) add a kind here and app-wide search comes for free.
//!
//! Matching is accent- and case-insensitive ("dang" finds "Đặng"): every word of the query must appear in
//! the object's title or body.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::text::fold;
use crate::{Result, Store};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ObjectKind {
    /// A board task (title + markdown description + text and URL custom field values).
    Task,
    /// A note (title + markdown body).
    Note,
    /// A drawing (title + the text of its live elements, a line each).
    Drawing,
}

impl ObjectKind {
    pub const ALL: &'static [ObjectKind] =
        &[ObjectKind::Task, ObjectKind::Note, ObjectKind::Drawing];
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub text: String,
    /// Empty = every kind.
    #[serde(default)]
    pub kinds: Vec<ObjectKind>,
    /// Default 50.
    pub limit: Option<usize>,
    /// The board whose tasks are searched: a project's id or name; `None` = the current project. Notes and drawings
    /// always come from the personal workspace.
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub kind: ObjectKind,
    pub id: String,
    pub title: String,
    /// Where the object lives (a task's column name; `None` for a note or a drawing).
    pub container: Option<String>,
    /// A short excerpt of the body around the first match, if the body matched.
    pub snippet: Option<String>,
}

/// Searches live objects of the requested kinds (the tasks of one board, the notes); title matches rank first.
pub fn search(store: &Store, query: &SearchQuery) -> Result<Vec<SearchHit>> {
    let kinds: &[ObjectKind] = if query.kinds.is_empty() {
        ObjectKind::ALL
    } else {
        &query.kinds
    };
    let limit = query.limit.unwrap_or(50);
    let personal = store.workspace_id();
    let board = crate::projects::scope(store.conn(), personal, query.project.as_deref())?;
    let mut hits = Vec::new();
    for kind in kinds {
        let ws = match kind {
            ObjectKind::Task => board.as_str(),
            ObjectKind::Note | ObjectKind::Drawing => personal,
        };
        hits.extend(search_kind(store.conn(), ws, *kind, &query.text)?);
    }
    hits.sort_by_key(|(rank, _)| *rank);
    Ok(hits.into_iter().take(limit).map(|(_, h)| h).collect())
}

/// Ids of the live objects of `kind` that match `text`, best first.
pub(crate) fn matching_ids(
    conn: &Connection,
    ws: &str,
    kind: ObjectKind,
    text: &str,
) -> Result<Vec<String>> {
    Ok(search_kind(conn, ws, kind, text)?
        .into_iter()
        .map(|(_, h)| h.id)
        .collect())
}

fn search_kind(
    conn: &Connection,
    ws: &str,
    kind: ObjectKind,
    text: &str,
) -> Result<Vec<(u8, SearchHit)>> {
    match kind {
        ObjectKind::Task => search_tasks(conn, ws, text),
        ObjectKind::Note => search_notes(conn, ws, text),
        ObjectKind::Drawing => search_drawings(conn, ws, text),
    }
}

fn terms(text: &str) -> Vec<String> {
    fold(text).split_whitespace().map(str::to_string).collect()
}

/// (rank, hit): rank 0 = every word in the title, 1 = otherwise.
fn search_tasks(conn: &Connection, ws: &str, text: &str) -> Result<Vec<(u8, SearchHit)>> {
    let terms = terms(text);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    // The body: the description, then the task's text and URL custom field values (active fields), a line each.
    let mut stmt = conn.prepare_cached(
        "SELECT id, title, body, column_name, wd_fold(title), wd_fold(body) FROM (
            SELECT t.id AS id, t.title AS title, c.name AS column_name, t.updated_at AS changed,
                t.description || coalesce(char(10) || (
                    SELECT group_concat(json_extract(v.value, '$'), char(10))
                    FROM board_field_values v JOIN board_fields f ON f.id = v.field_id
                    WHERE v.task_id = t.id AND v.deleted = 0 AND f.deleted = 0 AND f.kind IN ('text', 'url')
                      AND json_valid(v.value) AND json_type(v.value) = 'text'
                ), '') AS body
            FROM board_tasks t JOIN board_columns c ON c.id = t.column_id
            WHERE t.workspace_id = ?1 AND t.deleted = 0 AND c.deleted = 0
         )
         ORDER BY changed DESC, id",
    )?;
    let rows = stmt.query_map([ws], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, description, column, ftitle, fdesc) = row?;
        if let Some((rank, snippet)) = matches(&terms, &ftitle, &description, &fdesc) {
            out.push((
                rank,
                SearchHit {
                    kind: ObjectKind::Task,
                    id,
                    title,
                    container: Some(column),
                    snippet,
                },
            ));
        }
    }
    Ok(out)
}

/// (rank, hit) of live notes, pinned first, then most recently changed.
fn search_notes(conn: &Connection, ws: &str, text: &str) -> Result<Vec<(u8, SearchHit)>> {
    let terms = terms(text);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, title, body, wd_fold(title), wd_fold(body) FROM notes
         WHERE workspace_id = ?1 AND deleted = 0
         ORDER BY pinned DESC, updated_at DESC, id",
    )?;
    let rows = stmt.query_map([ws], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, body, ftitle, fbody) = row?;
        if let Some((rank, snippet)) = matches(&terms, &ftitle, &body, &fbody) {
            out.push((
                rank,
                SearchHit {
                    kind: ObjectKind::Note,
                    id,
                    title,
                    container: None,
                    snippet,
                },
            ));
        }
    }
    Ok(out)
}

/// (rank, hit) of live drawings, pinned first, then most recently changed; the body is the text of the drawing's live
/// elements, bottom first, a line each.
fn search_drawings(conn: &Connection, ws: &str, text: &str) -> Result<Vec<(u8, SearchHit)>> {
    let terms = terms(text);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, title, body, wd_fold(title), wd_fold(body) FROM (
            SELECT d.id AS id, d.title AS title, d.pinned AS pinned, d.updated_at AS changed,
                coalesce((
                    SELECT group_concat(text, char(10)) FROM (
                        SELECT e.text AS text FROM drawing_elements e
                        WHERE e.drawing_id = d.id AND e.deleted = 0 AND e.text <> ''
                        ORDER BY e.sort_key, e.id
                    )
                ), '') AS body
            FROM drawings d WHERE d.workspace_id = ?1 AND d.deleted = 0
         )
         ORDER BY pinned DESC, changed DESC, id",
    )?;
    let rows = stmt.query_map([ws], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, body, ftitle, fbody) = row?;
        if let Some((rank, snippet)) = matches(&terms, &ftitle, &body, &fbody) {
            out.push((
                rank,
                SearchHit {
                    kind: ObjectKind::Drawing,
                    id,
                    title,
                    container: None,
                    snippet,
                },
            ));
        }
    }
    Ok(out)
}

/// The matching rule of every kind: each (folded) term must appear in the folded title or body. Returns the rank
/// (0 = every term in the title, 1 = otherwise) and a snippet of the body around the first term found in it.
fn matches(
    terms: &[String],
    ftitle: &str,
    body: &str,
    fbody: &str,
) -> Option<(u8, Option<String>)> {
    let all = terms
        .iter()
        .all(|w| ftitle.contains(w.as_str()) || fbody.contains(w.as_str()));
    if !all {
        return None;
    }
    let in_title = terms.iter().all(|w| ftitle.contains(w.as_str()));
    let snippet = terms
        .iter()
        .find_map(|w| fbody.find(w.as_str()).map(|at| snippet(body, fbody, at)));
    Some((u8::from(!in_title), snippet))
}

/// ~100 characters of `original` around byte offset `at` of its folded form.
fn snippet(original: &str, folded: &str, at: usize) -> String {
    let char_at = folded[..at].chars().count();
    let chars: Vec<char> = original.chars().collect();
    // Folding keeps one char per char for Latin/Vietnamese text; otherwise start at the beginning.
    let center = if chars.len() == folded.chars().count() {
        char_at
    } else {
        0
    };
    let start = center.saturating_sub(40);
    let end = (start + 100).min(chars.len());
    let mut s: String = chars[start..end].iter().collect();
    s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        s.insert(0, '…');
    }
    if end < chars.len() {
        s.push('…');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{self, NewTask};

    #[test]
    fn finds_tasks_by_title_and_description_ignoring_accents() {
        let mut s = Store::open_in_memory().unwrap();
        board::create_task(
            &mut s,
            None,
            NewTask {
                title: "Gọi chị Thuỳ Trâm".into(),
                description: "Hỏi về hợp đồng ở Huế".into(),
                ..Default::default()
            },
        )
        .unwrap();
        board::create_task(
            &mut s,
            None,
            NewTask {
                title: "Fix login bug".into(),
                description: "Users in Huế can't sign in".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let q = |text: &str| {
            search(
                &s,
                &SearchQuery {
                    text: text.into(),
                    kinds: vec![ObjectKind::Task],
                    limit: None,
                    project: None,
                },
            )
            .unwrap()
        };
        let hits = q("thuy tram");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Gọi chị Thuỳ Trâm");
        assert_eq!(hits[0].container.as_deref(), Some("Pending"));
        // Both match "hue"; none match a missing word.
        assert_eq!(q("HUE").len(), 2);
        assert!(q("hue paris").is_empty());
        // Title matches rank first.
        let hits = q("login");
        assert_eq!(hits[0].title, "Fix login bug");
        let hits = q("sign");
        assert_eq!(
            hits[0].snippet.as_deref(),
            Some("Users in Huế can't sign in")
        );
        assert!(q("   ").is_empty());
    }
}
