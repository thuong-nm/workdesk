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
    /// A board task (title + markdown description).
    Task,
}

impl ObjectKind {
    pub const ALL: &'static [ObjectKind] = &[ObjectKind::Task];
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
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub kind: ObjectKind,
    pub id: String,
    pub title: String,
    /// Where the object lives (a task's column name).
    pub container: Option<String>,
    /// A short excerpt of the body around the first match, if the body matched.
    pub snippet: Option<String>,
}

/// Searches live objects of the requested kinds; title matches rank first.
pub fn search(store: &Store, query: &SearchQuery) -> Result<Vec<SearchHit>> {
    let kinds: &[ObjectKind] = if query.kinds.is_empty() {
        ObjectKind::ALL
    } else {
        &query.kinds
    };
    let limit = query.limit.unwrap_or(50);
    let mut hits = Vec::new();
    for kind in kinds {
        match kind {
            ObjectKind::Task => hits.extend(search_tasks(
                store.conn(),
                store.workspace_id(),
                &query.text,
            )?),
        }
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
    Ok(match kind {
        ObjectKind::Task => search_tasks(conn, ws, text)?,
    }
    .into_iter()
    .map(|(_, h)| h.id)
    .collect())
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
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, t.title, t.description, c.name, wd_fold(t.title), wd_fold(t.description)
         FROM board_tasks t JOIN board_columns c ON c.id = t.column_id
         WHERE t.workspace_id = ?1 AND t.deleted = 0 AND c.deleted = 0
         ORDER BY t.updated_at DESC, t.id",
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
        let all = terms
            .iter()
            .all(|w| ftitle.contains(w.as_str()) || fdesc.contains(w.as_str()));
        if !all {
            continue;
        }
        let in_title = terms.iter().all(|w| ftitle.contains(w.as_str()));
        let snippet = terms.iter().find_map(|w| {
            fdesc
                .find(w.as_str())
                .map(|at| snippet(&description, &fdesc, at))
        });
        out.push((
            if in_title { 0 } else { 1 },
            SearchHit {
                kind: ObjectKind::Task,
                id,
                title,
                container: Some(column),
                snippet,
            },
        ));
    }
    Ok(out)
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
            NewTask {
                title: "Gọi chị Thuỳ Trâm".into(),
                description: "Hỏi về hợp đồng ở Huế".into(),
                ..Default::default()
            },
        )
        .unwrap();
        board::create_task(
            &mut s,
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
