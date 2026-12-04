//! The JSON shapes tools return. Every reference to a column, type or person carries both its id and its
//! name, so the AI app can show names and pass ids back.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use workdesk_core::board::{
    Column, DueTask, DueWhen, Field, FieldKind, Person, Task, TaskType, TaskUpdate,
    UPDATE_KIND_MOVE,
};
use workdesk_core::drawings::{self, Bounds, Drawing, Element, ElementKind};
use workdesk_core::notes::Note;
use workdesk_core::projects::{Invitation, Member, Project};

use crate::ToolError;

/// Characters of description shown in task lists.
pub(crate) const PREVIEW_CHARS: usize = 200;

/// Characters of body shown in note lists.
pub(crate) const NOTE_SNIPPET_CHARS: usize = 120;

#[derive(Debug, Clone, Serialize)]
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
    /// Its tasks are finished (no due-date reminders).
    pub done: bool,
}

impl ColumnOut {
    pub fn new(c: &Column, index: usize) -> Self {
        ColumnOut {
            id: c.id.clone(),
            name: c.name.clone(),
            color: c.color.clone(),
            task_count: c.task_count,
            position: index + 1,
            done: c.done,
        }
    }
}

/// A task that is due, with its board.
#[derive(Debug, Serialize)]
pub(crate) struct DueTaskOut {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub start_date: Option<String>,
    /// "overdue", "today" or "upcoming".
    pub when: &'static str,
    pub column: Ref,
    pub project: Ref,
    pub personal: bool,
}

impl From<&DueTask> for DueTaskOut {
    fn from(t: &DueTask) -> Self {
        DueTaskOut {
            id: t.id.clone(),
            title: t.title.clone(),
            due_date: t.due_date.clone(),
            start_date: t.start_date.clone(),
            when: match t.when {
                DueWhen::Overdue => "overdue",
                DueWhen::Today => "today",
                DueWhen::Upcoming => "upcoming",
            },
            column: Ref {
                id: t.column_id.clone(),
                name: t.column_name.clone(),
            },
            project: Ref {
                id: t.project_id.clone(),
                name: t.project_name.clone(),
            },
            personal: t.personal,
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

/// A custom field value as the AI app reads it: a select option by its name, a multi-select by its option names; the
/// other kinds as stored (text, number, true/false, "YYYY-MM-DD").
fn display_value(field: &Field, value: &Value) -> Value {
    let name = |id: &Value| {
        id.as_str()
            .and_then(|id| field.options.iter().find(|o| o.id == id))
            .map_or_else(|| id.clone(), |o| Value::String(o.name.clone()))
    };
    match (field.kind, value) {
        (FieldKind::Select, v) => name(v),
        (FieldKind::MultiSelect, Value::Array(ids)) => Value::Array(ids.iter().map(name).collect()),
        (_, v) => v.clone(),
    }
}

/// A task's custom field values by field name (`fields`: the board's active fields; empty values left out).
fn field_values(t: &Task, fields: &[Field]) -> BTreeMap<String, Value> {
    fields
        .iter()
        .filter_map(|f| Some((f.name.clone(), display_value(f, t.values.get(&f.id)?))))
        .collect()
}

/// A task in the trash (board_list_trash).
#[derive(Debug, Serialize)]
pub(crate) struct TrashedOut {
    #[serde(flatten)]
    pub task: TaskSummary,
    /// When it went to the trash (UTC).
    pub trashed_at: String,
    /// Its board, when the list covers every board (`all_projects`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<Ref>,
}

/// A task in a list: everything but the full description.
#[derive(Debug, Serialize)]
pub(crate) struct TaskSummary {
    pub id: String,
    /// The task's code (its board's code and number, e.g. "WEB-00011"; "#00011" on a board without a code). Absent
    /// before it has a number.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    pub title: String,
    pub column: Ref,
    #[serde(rename = "type")]
    pub task_type: Option<TypeOut>,
    pub source: String,
    pub assignees: Vec<Ref>,
    /// `YYYY-MM-DD` or null.
    pub start_date: Option<String>,
    /// `YYYY-MM-DD` or null.
    pub due_date: Option<String>,
    /// "urgent", "high", "medium", "low" or null.
    pub priority: Option<String>,
    /// Custom field values by field name; fields without a value are left out.
    pub fields: BTreeMap<String, Value>,
    /// The start of the markdown description, whitespace collapsed.
    pub description_preview: String,
    /// The description is longer than the preview (board_get_task returns all of it).
    pub description_truncated: bool,
    /// The task has a source detail (board_get_task returns it).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_source_detail: bool,
    /// 1-based place in its column (1 = top), when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
    pub updated_at: String,
}

impl TaskSummary {
    /// `fields`: the custom fields of the task's board (for the names of its values).
    pub fn new(t: &Task, fields: &[Field]) -> Self {
        let (description_preview, description_truncated) = preview(&t.description, PREVIEW_CHARS);
        TaskSummary {
            id: t.id.clone(),
            code: t.code.clone(),
            title: t.title.clone(),
            column: Ref {
                id: t.column_id.clone(),
                name: t.column_name.clone(),
            },
            task_type: type_of(t),
            source: t.source.clone(),
            assignees: people_out(&t.assignees),
            start_date: t.start_date.clone(),
            due_date: t.due_date.clone(),
            priority: t.priority.clone(),
            fields: field_values(t, fields),
            description_preview,
            description_truncated,
            has_source_detail: !t.source_detail.is_empty(),
            position: None,
            updated_at: iso_utc(t.updated_at),
        }
    }
}

/// One task with its whole description.
#[derive(Debug, Serialize)]
pub(crate) struct TaskFull {
    pub id: String,
    /// The task's code (e.g. "WEB-00011"); absent before it has a number.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    pub title: String,
    pub column: Ref,
    #[serde(rename = "type")]
    pub task_type: Option<TypeOut>,
    pub source: String,
    pub assignees: Vec<Ref>,
    /// `YYYY-MM-DD` or null.
    pub start_date: Option<String>,
    /// `YYYY-MM-DD` or null.
    pub due_date: Option<String>,
    /// "urgent", "high", "medium", "low" or null.
    pub priority: Option<String>,
    /// Custom field values by field name; fields without a value are left out.
    pub fields: BTreeMap<String, Value>,
    /// Markdown.
    pub description: String,
    /// The task as its source has it, in markdown; absent when there is none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source_detail: String,
    /// Who created it (for tasks created here, the AI app's name: [`crate::client::author`]); absent when unknown.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub created_by: String,
    /// 1-based place in its column (1 = top), when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
    pub in_trash: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl TaskFull {
    /// `fields`: the custom fields of the task's board (for the names of its values).
    pub fn new(t: &Task, fields: &[Field]) -> Self {
        TaskFull {
            id: t.id.clone(),
            code: t.code.clone(),
            title: t.title.clone(),
            column: Ref {
                id: t.column_id.clone(),
                name: t.column_name.clone(),
            },
            task_type: type_of(t),
            source: t.source.clone(),
            assignees: people_out(&t.assignees),
            start_date: t.start_date.clone(),
            due_date: t.due_date.clone(),
            priority: t.priority.clone(),
            fields: field_values(t, fields),
            description: t.description.clone(),
            source_detail: t.source_detail.clone(),
            created_by: t.created_by.clone(),
            position: None,
            in_trash: t.deleted,
            created_at: iso_utc(t.created_at),
            updated_at: iso_utc(t.updated_at),
        }
    }
}

/// An option of a select or multi-select field.
#[derive(Debug, Serialize)]
pub(crate) struct OptionOut {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// A custom field of a board.
#[derive(Debug, Serialize)]
pub(crate) struct FieldOut {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    /// Select and multi-select fields only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<OptionOut>,
    /// Shown on the task cards in the app.
    pub show_on_card: bool,
}

impl From<&Field> for FieldOut {
    fn from(f: &Field) -> Self {
        FieldOut {
            id: f.id.clone(),
            name: f.name.clone(),
            kind: f.kind.as_str(),
            options: f
                .options
                .iter()
                .map(|o| OptionOut {
                    id: o.id.clone(),
                    name: o.name.clone(),
                    color: o.color.clone(),
                })
                .collect(),
            show_on_card: f.show_on_card,
        }
    }
}

/// An entry of a task's timeline.
#[derive(Debug, Serialize)]
pub(crate) struct UpdateOut {
    pub id: String,
    /// When it happened (UTC).
    pub at: String,
    pub text: String,
    /// Who wrote it, or who moved the task for a column change (for what was done here, the AI app's name:
    /// [`crate::client::author`]; may be empty).
    pub author: String,
    /// Set when the entry is a column change the app recorded (D94): the columns' names as they were then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column_change: Option<ColumnChangeOut>,
}

/// A recorded column change of a task.
#[derive(Debug, Serialize)]
pub(crate) struct ColumnChangeOut {
    pub from: String,
    pub to: String,
}

impl From<&TaskUpdate> for UpdateOut {
    fn from(u: &TaskUpdate) -> Self {
        UpdateOut {
            id: u.id.clone(),
            at: iso_utc(u.at),
            text: u.text.clone(),
            author: u.author.clone(),
            column_change: (u.kind == UPDATE_KIND_MOVE).then(|| ColumnChangeOut {
                from: u.from_column.clone(),
                to: u.to_column.clone(),
            }),
        }
    }
}

/// A member of a project.
#[derive(Debug, Serialize)]
pub(crate) struct MemberOut {
    pub name: String,
    pub email: String,
    pub role: &'static str,
}

impl From<&Member> for MemberOut {
    fn from(m: &Member) -> Self {
        MemberOut {
            name: m.name.clone(),
            email: m.email.clone(),
            role: m.role.as_str(),
        }
    }
}

/// A board of the database: the personal one or a project.
#[derive(Debug, Serialize)]
pub(crate) struct ProjectOut {
    pub id: String,
    pub name: String,
    /// Its short code (e.g. "WEB"): the board tools take it as `project`. Absent for the personal board and for a
    /// project whose owner has not given it one yet.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// Its icon: the emoji, or "image" for a picture. Absent when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The user's own private board (it holds the notes; it can't be shared).
    pub personal: bool,
    /// The board the Workdesk app shows (the board tools' default).
    pub current: bool,
    /// The user's role: "owner", "manager" or "developer" (sees and changes only the tasks assigned to them).
    pub role: &'static str,
    /// The owner first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<MemberOut>,
    /// Email addresses invited and not joined yet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pending_invites: Vec<String>,
    /// Known to the sync server (false: created here, registered at the app's next sync).
    pub on_server: bool,
}

impl From<&Project> for ProjectOut {
    fn from(p: &Project) -> Self {
        ProjectOut {
            id: p.id.clone(),
            name: p.name.clone(),
            code: p.code.clone(),
            icon: match p.icon.strip_prefix("emoji:") {
                Some(emoji) => Some(emoji.to_string()),
                None if p.icon.is_empty() => None,
                None => Some("image".into()),
            },
            personal: p.personal,
            current: p.current,
            role: p.role.as_str(),
            members: p.members.iter().map(MemberOut::from).collect(),
            pending_invites: p.invites.iter().map(|i| i.email.clone()).collect(),
            on_server: p.registered,
        }
    }
}

/// An invitation to the user.
#[derive(Debug, Serialize)]
pub(crate) struct InvitationOut {
    pub project_id: String,
    pub project_name: String,
    pub invited_by: String,
}

impl From<&Invitation> for InvitationOut {
    fn from(i: &Invitation) -> Self {
        InvitationOut {
            project_id: i.project_id.clone(),
            project_name: i.project_name.clone(),
            invited_by: match (i.invited_by_name.trim(), i.invited_by_email.trim()) {
                ("", email) => email.to_string(),
                (name, "") => name.to_string(),
                (name, email) => format!("{name} ({email})"),
            },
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

/// A drawing, without its elements (drawings_get describes them).
#[derive(Debug, Serialize)]
pub(crate) struct DrawingOut {
    pub id: String,
    pub title: String,
    pub pinned: bool,
    /// How many shapes, connectors, texts and freehand strokes it holds.
    pub element_count: usize,
    pub in_trash: bool,
    /// When its title or content last changed (or it was trashed / restored).
    pub updated_at: String,
}

impl From<&Drawing> for DrawingOut {
    fn from(d: &Drawing) -> Self {
        DrawingOut {
            id: d.id.clone(),
            title: d.title.clone(),
            pinned: d.pinned,
            element_count: d.element_count,
            in_trash: d.deleted,
            updated_at: iso_utc(d.updated_at),
        }
    }
}

/// A box on a drawing, in whole px (y grows downward; x, y is the top-left corner).
#[derive(Debug, Serialize)]
pub(crate) struct BoundsOut {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl From<&Bounds> for BoundsOut {
    fn from(b: &Bounds) -> Self {
        BoundsOut {
            x: b.x.round() as i64,
            y: b.y.round() as i64,
            w: b.w.round() as i64,
            h: b.h.round() as i64,
        }
    }
}

/// One element of a drawing, without a stroke's points.
#[derive(Debug, Serialize)]
pub(crate) struct ElementOut {
    pub id: String,
    /// "shape", "connector", "text" or "stroke".
    pub kind: &'static str,
    /// A shape's outline or a stroke's tool.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub shape: String,
    pub text: String,
    /// The box of a shape or a text, the extent of a stroke (absent for a connector: it follows what it joins).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<BoundsOut>,
    /// Colours (palette roles) and the other drawing properties.
    pub style: Value,
    /// A connector's ends and route.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<Value>,
}

/// A shape's or a text's `{x, y, w, h}` as stored (a rotated one turns about its centre).
fn stored_box(geometry: &Value) -> Option<BoundsOut> {
    let number = |key: &str| Some(geometry.get(key)?.as_f64()?.round() as i64);
    Some(BoundsOut {
        x: number("x")?,
        y: number("y")?,
        w: number("w")?,
        h: number("h")?,
    })
}

impl From<&Element> for ElementOut {
    fn from(e: &Element) -> Self {
        let bounds = match e.kind {
            ElementKind::Shape | ElementKind::Text => stored_box(&e.geometry),
            ElementKind::Stroke => drawings::element_bounds(e).map(|b| BoundsOut::from(&b)),
            ElementKind::Connector => None,
        };
        ElementOut {
            id: e.id.clone(),
            kind: e.kind.as_str(),
            shape: e.shape.clone(),
            text: e.text.clone(),
            bounds,
            style: e.style.clone(),
            binding: (e.kind == ElementKind::Connector).then(|| e.binding.clone()),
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

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's days_from_civil).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

const MS_PER_DAY: i64 = 86_400_000;

/// Reads a moment the AI app gives as ISO 8601 — a date (`2026-03-14`: midday UTC, so it falls on that day in nearly every
/// time zone) or a date and time (`2026-03-14T09:30`, seconds and fractions optional, `T` or a space; UTC unless it
/// ends with `Z` or an offset like `+07:00`) — as ms since the Unix epoch.
pub(crate) fn parse_when(text: &str) -> Result<i64, ToolError> {
    let t = text.trim();
    let bad = || {
        ToolError::new(format!(
            "\"{t}\" is not a date or time Workdesk can read. Use ISO 8601: a date like \"2026-03-14\", or a date \
             and time like \"2026-03-14T09:30\" (UTC) or \"2026-03-14T09:30+07:00\"."
        ))
    };
    let digits = |s: &str| -> Result<i64, ToolError> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        s.parse().map_err(|_| bad())
    };
    let date = t.get(..10).ok_or_else(bad)?;
    let rest = &t[10..];
    if date.as_bytes()[4] != b'-' || date.as_bytes()[7] != b'-' {
        return Err(bad());
    }
    let (y, m, d) = (
        digits(&date[..4])?,
        digits(&date[5..7])?,
        digits(&date[8..])?,
    );
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Err(bad());
    }
    let days = days_from_civil(y, m, d);
    // 2026-02-30 and the like: the day must survive the round trip.
    if !iso_utc(days * MS_PER_DAY).starts_with(date) {
        return Err(bad());
    }
    if rest.is_empty() {
        return Ok(days * MS_PER_DAY + MS_PER_DAY / 2);
    }
    let rest = rest.strip_prefix(['T', 't', ' ']).ok_or_else(bad)?;
    let (time, offset_minutes) = if let Some(time) = rest.strip_suffix(['Z', 'z']) {
        (time, 0)
    } else if let Some(i) = rest
        .get(5..)
        .and_then(|r| r.find(['+', '-']))
        .map(|i| i + 5)
    {
        let sign = if rest.as_bytes()[i] == b'-' { -1 } else { 1 };
        let zone = rest[i + 1..].replace(':', "");
        if zone.len() != 4 && zone.len() != 2 {
            return Err(bad());
        }
        let hours = digits(&zone[..2])?;
        let minutes = if zone.len() == 4 {
            digits(&zone[2..])?
        } else {
            0
        };
        if hours > 14 || minutes > 59 {
            return Err(bad());
        }
        (&rest[..i], sign * (hours * 60 + minutes))
    } else {
        (rest, 0)
    };
    let (clock, fraction) = time.split_once(['.', ',']).unwrap_or((time, ""));
    let parts: Vec<&str> = clock.split(':').collect();
    let (h, min, sec) = match parts.as_slice() {
        [h, m] => (digits(h)?, digits(m)?, 0),
        [h, m, s] => (digits(h)?, digits(m)?, digits(s)?),
        _ => return Err(bad()),
    };
    if h > 23 || min > 59 || sec > 59 || parts.iter().any(|p| p.len() != 2) {
        return Err(bad());
    }
    let ms = if fraction.is_empty() {
        0
    } else {
        let f = digits(fraction)?;
        let n = fraction.len().min(18) as u32;
        // To milliseconds, extra digits dropped.
        if n >= 3 {
            f / 10_i64.pow(n - 3)
        } else {
            f * 10_i64.pow(3 - n)
        }
    };
    Ok(days * MS_PER_DAY + ((h * 60 + min - offset_minutes) * 60 + sec) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_in_iso_8601() {
        let day = |s: &str| parse_when(s).unwrap();
        assert_eq!(iso_utc(day("2026-03-14")), "2026-03-14T12:00:00Z");
        assert_eq!(iso_utc(day(" 2026-03-14T09:30 ")), "2026-03-14T09:30:00Z");
        assert_eq!(iso_utc(day("2026-03-14 09:30:15Z")), "2026-03-14T09:30:15Z");
        assert_eq!(
            iso_utc(day("2026-03-14T09:30+07:00")),
            "2026-03-14T02:30:00Z"
        );
        assert_eq!(
            iso_utc(day("2026-03-14T23:30-0500")),
            "2026-03-15T04:30:00Z"
        );
        assert_eq!(day("2026-03-14T09:30:00.250Z") % 1000, 250);
        assert_eq!(day("1970-01-01T00:00Z"), 0);
        assert_eq!(iso_utc(day("2024-02-29T12:34:56Z")), "2024-02-29T12:34:56Z");
        for bad in [
            "",
            "yesterday",
            "2026-02-30",
            "2026-13-01",
            "14/03/2026",
            "2026-03-14T25:00",
            "2026-03-14T9:30",
            "2026-03-14T09:30+7",
            "2026-03-14X09:30",
            "Đặng-03-14",
        ] {
            let e = parse_when(bad).unwrap_err().0;
            assert!(e.contains("ISO 8601"), "{bad}: {e}");
        }
    }

    #[test]
    fn field_values_read_by_name() {
        let field = |id: &str, name: &str, kind: FieldKind| Field {
            id: id.into(),
            name: name.into(),
            kind,
            options: vec![workdesk_core::board::FieldOption {
                id: "o1".into(),
                name: "High".into(),
                color: "red".into(),
            }],
            show_on_card: false,
            sort_key: "a".into(),
            deleted: false,
            created_at: 0,
            updated_at: 0,
        };
        let fields = [
            field("f1", "Priority", FieldKind::Select),
            field("f2", "Tags", FieldKind::MultiSelect),
            field("f3", "Points", FieldKind::Number),
            field("f4", "Empty", FieldKind::Text),
        ];
        let task = Task {
            id: "t".into(),
            project_id: "w".into(),
            title: "T".into(),
            column_id: "c".into(),
            column_name: "Pending".into(),
            type_id: None,
            type_name: None,
            type_color: None,
            source: String::new(),
            description: String::new(),
            source_detail: String::new(),
            number: Some(11),
            code: "WEB-00011".into(),
            created_by: String::new(),
            created_by_person: String::new(),
            assignees: vec![],
            sort_key: "a".into(),
            start_date: Some("2026-03-14".into()),
            due_date: None,
            priority: Some("high".into()),
            created_at: 0,
            updated_at: 0,
            deleted: false,
            values: [
                ("f1".to_string(), serde_json::json!("o1")),
                ("f2".to_string(), serde_json::json!(["o1"])),
                ("f3".to_string(), serde_json::json!(3)),
            ]
            .into_iter()
            .collect(),
        };
        let out = serde_json::to_value(TaskSummary::new(&task, &fields)).unwrap();
        assert_eq!(out["code"], "WEB-00011");
        assert!(out.get("has_source_detail").is_none());
        assert_eq!(
            out["fields"],
            serde_json::json!({ "Priority": "High", "Tags": ["High"], "Points": 3 })
        );
        assert_eq!(out["start_date"], "2026-03-14");
        assert!(out["due_date"].is_null());
        assert_eq!(out["priority"], "high");
    }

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
