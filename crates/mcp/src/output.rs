//! The JSON shapes tools return. Every reference to a column, type or person carries both its id and its
//! name, so Claude can show names and pass ids back.

use serde::Serialize;
use workdesk_core::board::{Column, Person, Task, TaskType};
use workdesk_core::notes::Note;

/// Characters of description shown in task lists.
pub(crate) const PREVIEW_CHARS: usize = 200;

/// Characters of body shown in note lists.
pub(crate) const NOTE_SNIPPET_CHARS: usize = 120;

#[derive(Debug, Serialize)]
pub(crate) struct Ref {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct TypeOut {
    pub id: String,
    pub name: String,
    /// Palette role of the badge.
    pub color: String,
}

impl From<&TaskType> for TypeOut {
    fn from(t: &TaskType) -> Self {
        TypeOut {
            id: t.id.clone(),
            name: t.name.clone(),
            color: t.color.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct ColumnOut {
    pub id: String,
    pub name: String,
    pub color: String,
    pub task_count: i64,
    /// 1-based, left to right.
    pub position: usize,
}

impl ColumnOut {
    pub fn new(c: &Column, index: usize) -> Self {
        ColumnOut {
            id: c.id.clone(),
            name: c.name.clone(),
            color: c.color.clone(),
            task_count: c.task_count,
            position: index + 1,
        }
    }
}

pub(crate) fn column_ref(c: &Column) -> Ref {
    Ref {
        id: c.id.clone(),
        name: c.name.clone(),
    }
}

fn person_ref(p: &Person) -> Ref {
    Ref {
        id: p.id.clone(),
        name: p.name.clone(),
    }
}

pub(crate) fn people_out(people: &[Person]) -> Vec<Ref> {
    people.iter().map(person_ref).collect()
}

fn type_of(t: &Task) -> Option<TypeOut> {
    Some(TypeOut {
        id: t.type_id.clone()?,
        name: t.type_name.clone().unwrap_or_default(),
        color: t.type_color.clone().unwrap_or_default(),
    })
}

/// A task in a list: everything but the full description.
#[derive(Debug, Serialize)]
pub(crate) struct TaskSummary {
    pub id: String,
    pub title: String,
    pub column: Ref,
    #[serde(rename = "type")]
    pub task_type: Option<TypeOut>,
    pub source: String,
    pub assignees: Vec<Ref>,
    /// The start of the markdown description, whitespace collapsed.
    pub description_preview: String,
    /// The description is longer than the preview (board_get_task returns all of it).
    pub description_truncated: bool,
    /// 1-based place in its column (1 = top), when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
    pub updated_at: String,
}

impl From<&Task> for TaskSummary {
    fn from(t: &Task) -> Self {
        let (description_preview, description_truncated) = preview(&t.description, PREVIEW_CHARS);
        TaskSummary {
            id: t.id.clone(),
            title: t.title.clone(),
            column: Ref {
                id: t.column_id.clone(),
                name: t.column_name.clone(),
            },
            task_type: type_of(t),
            source: t.source.clone(),
            assignees: people_out(&t.assignees),
            description_preview,
            description_truncated,
            position: None,
            updated_at: iso_utc(t.updated_at),
        }
    }
}

/// One task with its whole description.
#[derive(Debug, Serialize)]
pub(crate) struct TaskFull {
    pub id: String,
    pub title: String,
    pub column: Ref,
    #[serde(rename = "type")]
    pub task_type: Option<TypeOut>,
    pub source: String,
    pub assignees: Vec<Ref>,
    /// Markdown.
    pub description: String,
    /// 1-based place in its column (1 = top), when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
    pub in_trash: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl From<&Task> for TaskFull {
    fn from(t: &Task) -> Self {
        TaskFull {
            id: t.id.clone(),
            title: t.title.clone(),
            column: Ref {
                id: t.column_id.clone(),
                name: t.column_name.clone(),
            },
            task_type: type_of(t),
            source: t.source.clone(),
            assignees: people_out(&t.assignees),
            description: t.description.clone(),
            position: None,
            in_trash: t.deleted,
            created_at: iso_utc(t.created_at),
            updated_at: iso_utc(t.updated_at),
        }
    }
}

/// A note in a list: everything but the full body.
#[derive(Debug, Serialize)]
pub(crate) struct NoteSummary {
    pub id: String,
    pub title: String,
    pub pinned: bool,
    /// The start of the markdown body, whitespace collapsed.
    pub snippet: String,
    /// The body is longer than the snippet (notes_get returns all of it).
    pub snippet_truncated: bool,
    pub updated_at: String,
}

impl From<&Note> for NoteSummary {
    fn from(n: &Note) -> Self {
        let (snippet, snippet_truncated) = preview(&n.body, NOTE_SNIPPET_CHARS);
        NoteSummary {
            id: n.id.clone(),
            title: n.title.clone(),
            pinned: n.pinned,
            snippet,
            snippet_truncated,
            updated_at: iso_utc(n.updated_at),
        }
    }
}

/// One note with its whole body.
#[derive(Debug, Serialize)]
pub(crate) struct NoteFull {
    pub id: String,
    pub title: String,
    /// Markdown.
    pub body: String,
    pub pinned: bool,
    pub in_trash: bool,
    pub created_at: String,
    /// When the title or body last changed (or the note was trashed / restored).
    pub updated_at: String,
}

impl From<&Note> for NoteFull {
    fn from(n: &Note) -> Self {
        NoteFull {
            id: n.id.clone(),
            title: n.title.clone(),
            body: n.body.clone(),
            pinned: n.pinned,
            in_trash: n.deleted,
            created_at: iso_utc(n.created_at),
            updated_at: iso_utc(n.updated_at),
        }
    }
}

/// The first `max` characters of `text` with whitespace collapsed, and whether anything was cut.
pub(crate) fn preview(text: &str, max: usize) -> (String, bool) {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(max) {
        Some((cut, _)) => (format!("{}…", flat[..cut].trim_end()), true),
        None => (flat, false),
    }
}

/// Milliseconds since the epoch as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
pub(crate) fn iso_utc(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_cuts_on_characters_and_flattens_whitespace() {
        assert_eq!(preview("a\n\n  b", 10), ("a b".to_string(), false));
        let long = "Đặng ".repeat(100);
        let (p, cut) = preview(&long, 200);
        assert!(cut);
        assert!(p.ends_with('…'));
        assert!(p.chars().count() <= 201);
        assert_eq!(preview("", 200), (String::new(), false));
        let exact = "x".repeat(200);
        assert_eq!(preview(&exact, 200), (exact.clone(), false));
    }

    #[test]
    fn iso_dates() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_709_210_096_000), "2024-02-29T12:34:56Z");
        assert_eq!(iso_utc(1_798_761_599_999), "2026-12-31T23:59:59Z");
    }
}
