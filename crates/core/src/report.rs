//! Activity reports: what happened on the tasks of every board between two instants (a day, a week, a month or any
//! range), for "what did I do today?" (DECISIONS D125).
//!
//! Nothing is logged for it: the report is put together from what the database already keeps, and syncs, so it reads
//! the same on every device and covers the days before it existed:
//! - a task's creation: `board_tasks.created_at` and `created_by`;
//! - its column changes and the updates people wrote: `board_task_updates` (`kind` `move` or `''`), by `at`;
//! - the fields edited: the wall time of each field's stamp in `field_hlcs` (`docs/sync-protocol.md` → Local schema),
//!   for the task's own fields and its custom field values; going to the trash and coming back, from the stamp of
//!   `deleted`. A field stamp is the *last* change of that field, and names a device, not a person: edits carry no
//!   author and no previous value.

use std::collections::{BTreeMap, HashMap};

use chrono::{Local, NaiveDate, TimeZone};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::board::{task_code, UPDATE_KIND_MOVE};
use crate::projects::{boards, scope};
use crate::sync::{codec, fields::DELETED, Hlc};
use crate::text::name_key;
use crate::{Error, Result, Store};

/// The longest range a report covers, in days.
pub const MAX_SPAN_DAYS: i64 = 366;

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;
/// Field stamps this close after a task's creation belong to creating it (its first assignees, its number…), not to
/// an edit.
const CREATION_WINDOW_MS: i64 = 60_000;
/// Edits of one task this close together, with nothing else between them, read as one edit.
const EDIT_MERGE_MS: i64 = 2 * 60_000;
/// How far before the range a row's `updated_at` may lie and the row still be looked at for field stamps: a stamp's
/// wall time can run ahead of the writer's clock (the HLC observed a newer stamp from another device).
const STAMP_SKEW_MS: i64 = DAY_MS;

/// A task's own fields whose edits a report names, with the names it gives them (in the order it lists them). The
/// column (its moves are on the timeline), the order, the number and the bookkeeping fields are left out.
const EDITED_FIELDS: &[(&str, &str)] = &[
    ("title", "title"),
    ("description", "description"),
    ("type_id", "type"),
    ("priority", "priority"),
    ("start_date", "startDate"),
    ("due_date", "dueDate"),
    ("assignees", "assignees"),
    ("source", "source"),
    ("source_detail", "sourceDetail"),
];

/// What a report covers.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityQuery {
    /// Start of the range, included: ms since the Unix epoch.
    pub from: i64,
    /// End of the range, excluded: ms since the Unix epoch. At most [`MAX_SPAN_DAYS`] days after `from`.
    pub to: i64,
    /// The boards to cover (ids, codes or names); empty = every board.
    #[serde(default)]
    pub projects: Vec<String>,
    /// Only what this person did: an author's name as the events give it (case-insensitive; `""` = the events without
    /// one). Edits and trash moves, whose author is unknown, are then left out. `None` = everyone.
    #[serde(default)]
    pub author: Option<String>,
}

/// A report: the tasks something happened to in the range, board by board.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub from: i64,
    pub to: i64,
    /// The name this database writes as the author of the person's own changes: the signed-in account's name (else
    /// its address); `""` on the local profile, where the person's changes have no author.
    pub me: String,
    /// Everyone who created, moved or wrote something in the range (before the `author` filter): `me` first, then by
    /// how much they did. `""` stands for the events without an author.
    pub authors: Vec<String>,
    /// How many edits and trash moves the `author` filter left out (they have no author); 0 without the filter.
    pub unattributed_hidden: usize,
    /// What the report holds, counted (after the `author` filter).
    pub summary: ActivitySummary,
    /// The personal board first, then the projects (oldest first); only boards with something in the range.
    pub boards: Vec<BoardActivity>,
}

/// A report's counts.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySummary {
    /// Tasks something happened to.
    pub tasks: usize,
    /// Tasks moved to a column of finished tasks.
    pub done: usize,
    /// Tasks created.
    pub created: usize,
    /// Updates written.
    pub updates: usize,
    /// Column changes.
    pub moves: usize,
}

impl ActivitySummary {
    fn of(boards: &[BoardActivity]) -> Self {
        let mut s = Self::default();
        for task in boards.iter().flat_map(|b| &b.tasks) {
            s.tasks += 1;
            if task
                .events
                .iter()
                .any(|e| matches!(e, ActivityEvent::Moved { done: true, .. }))
            {
                s.done += 1;
            }
            for e in &task.events {
                match e {
                    ActivityEvent::Created { .. } => s.created += 1,
                    ActivityEvent::Update { .. } => s.updates += 1,
                    ActivityEvent::Moved { .. } => s.moves += 1,
                    _ => {}
                }
            }
        }
        s
    }
}

/// What happened on one board.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BoardActivity {
    pub project_id: String,
    pub name: String,
    /// The project's code (`WEB`); `""` = none.
    pub code: String,
    /// Most recently active first.
    pub tasks: Vec<TaskActivity>,
}

/// One task and what happened to it in the range.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskActivity {
    pub id: String,
    /// `WEB-00011`; `""` without a number.
    pub code: String,
    pub title: String,
    /// The column it is in now.
    pub column_name: String,
    /// That column's status colour (a palette role).
    pub column_color: String,
    /// That column holds finished tasks.
    pub column_done: bool,
    pub type_name: Option<String>,
    pub type_color: Option<String>,
    /// In the trash now.
    pub deleted: bool,
    /// Oldest first.
    pub events: Vec<ActivityEvent>,
}

/// Something that happened to a task. `at`: ms since the Unix epoch.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ActivityEvent {
    /// The task was created (`author`: who created it; `""` = unknown).
    Created { at: i64, author: String },
    /// It went from one column to another (names as they were then); `done`: the column it went to holds finished
    /// tasks (looked up by name among today's columns).
    Moved {
        at: i64,
        author: String,
        from: String,
        to: String,
        done: bool,
    },
    /// Someone wrote an update on its timeline (Markdown).
    Update {
        at: i64,
        author: String,
        id: String,
        text: String,
    },
    /// Fields were edited, the last time in the range: `fields` names the task's own fields (`title`, `description`,
    /// `type`, `priority`, `startDate`, `dueDate`, `assignees`, `source`, `sourceDetail`), `customFields` its custom
    /// fields by name. Who edited them is not known.
    Edited {
        at: i64,
        fields: Vec<String>,
        custom_fields: Vec<String>,
    },
    /// It went to the trash.
    Trashed { at: i64 },
    /// It came back from the trash.
    Restored { at: i64 },
}

impl ActivityEvent {
    pub fn at(&self) -> i64 {
        match self {
            Self::Created { at, .. }
            | Self::Moved { at, .. }
            | Self::Update { at, .. }
            | Self::Edited { at, .. }
            | Self::Trashed { at }
            | Self::Restored { at } => *at,
        }
    }

    /// Who did it; `None` when that is not known (edits, trash moves).
    pub fn author(&self) -> Option<&str> {
        match self {
            Self::Created { author, .. }
            | Self::Moved { author, .. }
            | Self::Update { author, .. } => Some(author),
            Self::Edited { .. } | Self::Trashed { .. } | Self::Restored { .. } => None,
        }
    }

    /// Order among events at the same time: creation first.
    fn rank(&self) -> u8 {
        match self {
            Self::Created { .. } => 0,
            Self::Restored { .. } => 1,
            Self::Edited { .. } => 2,
            Self::Moved { .. } => 3,
            Self::Update { .. } => 4,
            Self::Trashed { .. } => 5,
        }
    }
}

/// The range from the start of the local day `from` to the end of the local day `to` (both `YYYY-MM-DD`, both
/// included), in ms since the Unix epoch, in this computer's time zone.
pub fn local_days(from: &str, to: &str) -> Result<(i64, i64)> {
    let first = local_date(from, "The first day")?;
    let last = local_date(to, "The last day")?;
    if last < first {
        return Err(Error::Invalid(format!(
            "The last day ({last}) is before the first day ({first}); give the earlier day first."
        )));
    }
    let end = last.succ_opt().ok_or_else(|| {
        Error::Invalid(format!("The last day ({last}) is too far in the future."))
    })?;
    Ok((local_midnight(first), local_midnight(end)))
}

/// The instant `ms` (since the Unix epoch) in this computer's time zone: `2026-12-04T09:12:00+07:00`.
pub fn local_time(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(t) => t.format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
        None => ms.to_string(),
    }
}

/// Today in this computer's time zone, `YYYY-MM-DD`.
pub fn local_today() -> String {
    Local::now().date_naive().format("%Y-%m-%d").to_string()
}

fn local_date(value: &str, what: &str) -> Result<NaiveDate> {
    let day = crate::board::dates::parse(what, value)?.ok_or_else(|| {
        Error::Invalid(format!(
            "{what} is missing: give a date as YYYY-MM-DD (e.g. 2026-03-14)."
        ))
    })?;
    NaiveDate::parse_from_str(&day, "%Y-%m-%d")
        .map_err(|_| Error::Invalid(format!("{what} \"{day}\" is not a day chrono knows.")))
}

/// The first instant of a local day (a day whose midnight a clock change skips starts at the first time it has).
fn local_midnight(day: NaiveDate) -> i64 {
    let mut t = day.and_time(chrono::NaiveTime::MIN);
    for _ in 0..4 {
        if let Some(at) = Local.from_local_datetime(&t).earliest() {
            return at.timestamp_millis();
        }
        t += chrono::Duration::minutes(30);
    }
    Local
        .from_utc_datetime(&day.and_time(chrono::NaiveTime::MIN))
        .timestamp_millis()
}

fn check_range(from: i64, to: i64) -> Result<()> {
    if to <= from {
        return Err(Error::Invalid(format!(
            "The end of the range ({to}) must be after its start ({from}): milliseconds since the Unix epoch, the end \
             excluded."
        )));
    }
    // A local range of N days can be an hour longer than N × 24 h (the day the clocks go back).
    if to - from > MAX_SPAN_DAYS * DAY_MS + HOUR_MS {
        return Err(Error::Invalid(format!(
            "A report covers at most {MAX_SPAN_DAYS} days (this range has {}); pick a shorter range.",
            (to - from + DAY_MS - 1) / DAY_MS
        )));
    }
    Ok(())
}

/// What happened on the tasks of the boards `query` names between `query.from` and `query.to` (see the module docs).
pub fn activity(store: &Store, query: &ActivityQuery) -> Result<Activity> {
    check_range(query.from, query.to)?;
    let conn = store.conn();
    let personal = store.workspace_id();
    let named: Vec<String> = query
        .projects
        .iter()
        .filter(|p| !p.trim().is_empty())
        .map(|p| scope(conn, personal, Some(p)))
        .collect::<Result<_>>()?;
    let me = crate::projects::actor(conn, None, personal)?.0;
    let author = query.author.as_deref().map(name_key);

    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    let mut unattributed_hidden = 0;
    let mut out = Vec::new();
    for board in boards(conn, personal)? {
        if !named.is_empty() && !named.contains(&board.id) {
            continue;
        }
        let mut tasks = board_activity(conn, &board.id, query.from, query.to)?;
        for task in &mut tasks {
            for e in &task.events {
                if let Some(a) = e.author() {
                    counts
                        .entry(name_key(a))
                        .or_insert_with(|| (a.to_string(), 0))
                        .1 += 1;
                }
            }
            if let Some(author) = &author {
                unattributed_hidden += task.events.iter().filter(|e| e.author().is_none()).count();
                task.events
                    .retain(|e| e.author().is_some_and(|a| name_key(a) == *author));
            }
        }
        tasks.retain(|t| !t.events.is_empty());
        if tasks.is_empty() {
            continue;
        }
        out.push(BoardActivity {
            project_id: board.id,
            name: board.name,
            code: board.code,
            tasks,
        });
    }

    let me_key = name_key(&me);
    let mut authors: Vec<(String, (String, usize))> = counts.into_iter().collect();
    authors.sort_by(|(ka, (na, ca)), (kb, (nb, cb))| {
        (*kb == me_key)
            .cmp(&(*ka == me_key))
            .then(cb.cmp(ca))
            .then(na.cmp(nb))
    });
    Ok(Activity {
        from: query.from,
        to: query.to,
        me,
        authors: authors.into_iter().map(|(_, (name, _))| name).collect(),
        unattributed_hidden,
        summary: ActivitySummary::of(&out),
        boards: out,
    })
}

/// The tasks of the board `ws` something happened to in `[from, to)`, most recently active first.
fn board_activity(conn: &Connection, ws: &str, from: i64, to: i64) -> Result<Vec<TaskActivity>> {
    let mut events: HashMap<String, Vec<ActivityEvent>> = HashMap::new();
    let in_range = |at: i64| (from..to).contains(&at);

    // Created.
    let mut stmt = conn.prepare_cached(
        "SELECT id, created_at, created_by FROM board_tasks
         WHERE workspace_id = ?1 AND created_at >= ?2 AND created_at < ?3",
    )?;
    let rows = stmt.query_map(params![ws, from, to], |r| {
        Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
    })?;
    for r in rows {
        let (id, at, author) = r?;
        events
            .entry(id)
            .or_default()
            .push(ActivityEvent::Created { at, author });
    }

    // Column changes and written updates.
    let done = done_columns(conn, ws)?;
    let mut stmt = conn.prepare_cached(
        "SELECT u.id, u.task_id, u.at, u.text, u.author, u.kind, u.from_column, u.to_column
         FROM board_task_updates u JOIN board_tasks t ON t.id = u.task_id
         WHERE u.workspace_id = ?1 AND u.deleted = 0 AND u.at >= ?2 AND u.at < ?3",
    )?;
    let rows = stmt.query_map(params![ws, from, to], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
        ))
    })?;
    for r in rows {
        let (id, task_id, at, text, author, kind, from_column, to_column) = r?;
        let event = if kind == UPDATE_KIND_MOVE {
            ActivityEvent::Moved {
                at,
                author,
                done: done.get(&name_key(&to_column)).copied().unwrap_or(false),
                from: from_column,
                to: to_column,
            }
        } else {
            ActivityEvent::Update {
                at,
                author,
                id,
                text,
            }
        };
        events.entry(task_id).or_default().push(event);
    }

    // The task's own fields, and the trash: from the field stamps.
    let spec = codec::spec("board_tasks").expect("board_tasks is a synced table");
    let mut stmt = conn.prepare_cached(
        "SELECT id, created_at, deleted, hlc, device_id, field_hlcs FROM board_tasks
         WHERE workspace_id = ?1 AND updated_at >= ?2",
    )?;
    let rows = stmt.query_map(params![ws, from - STAMP_SKEW_MS], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)? != 0,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    for r in rows {
        let (id, created_at, deleted, hlc, device_id, field_hlcs) = r?;
        let stamps = codec::row_fields(spec, &field_hlcs, &hlc, &device_id);
        let edit_time = |key: &str| {
            stamps
                .get(key)
                .and_then(|s| wall_ms(s))
                .filter(|at| in_range(*at) && *at > created_at + CREATION_WINDOW_MS)
        };
        // One edit per write: the fields a write changed share its stamp.
        let mut by_stamp: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        for (key, name) in EDITED_FIELDS {
            if let Some(at) = edit_time(key) {
                by_stamp.entry(at).or_default().push((*name).to_string());
            }
        }
        let list = events.entry(id).or_default();
        for (at, fields) in by_stamp {
            list.push(ActivityEvent::Edited {
                at,
                fields,
                custom_fields: Vec::new(),
            });
        }
        if let Some(at) = edit_time(DELETED) {
            list.push(if deleted {
                ActivityEvent::Trashed { at }
            } else {
                ActivityEvent::Restored { at }
            });
        }
    }

    // Custom field values (each its own record, so its own stamp).
    let spec = codec::spec("board_field_values").expect("board_field_values is a synced table");
    let mut stmt = conn.prepare_cached(
        "SELECT v.task_id, f.name, t.created_at, v.hlc, v.device_id, v.field_hlcs
         FROM board_field_values v
         JOIN board_fields f ON f.id = v.field_id AND f.deleted = 0
         JOIN board_tasks t ON t.id = v.task_id
         WHERE v.workspace_id = ?1 AND v.deleted = 0 AND v.updated_at >= ?2
         ORDER BY f.sort_key, f.id",
    )?;
    let rows = stmt.query_map(params![ws, from - STAMP_SKEW_MS], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    for r in rows {
        let (task_id, name, created_at, hlc, device_id, field_hlcs) = r?;
        let at = codec::row_fields(spec, &field_hlcs, &hlc, &device_id)
            .get("value")
            .and_then(|s| wall_ms(s))
            .filter(|at| in_range(*at) && *at > created_at + CREATION_WINDOW_MS);
        if let Some(at) = at {
            events
                .entry(task_id)
                .or_default()
                .push(ActivityEvent::Edited {
                    at,
                    fields: Vec::new(),
                    custom_fields: vec![name],
                });
        }
    }

    let mut out = Vec::new();
    for (id, mut list) in events {
        if list.is_empty() {
            continue;
        }
        let Some(mut task) = task_header(conn, &id)? else {
            continue;
        };
        list.sort_by(|a, b| a.at().cmp(&b.at()).then(a.rank().cmp(&b.rank())));
        task.events = merge_edits(list);
        out.push(task);
    }
    out.sort_by(|a, b| {
        let last = |t: &TaskActivity| t.events.last().map_or(0, ActivityEvent::at);
        last(b).cmp(&last(a)).then(a.id.cmp(&b.id))
    });
    Ok(out)
}

/// The wall time (ms) of a field stamp `"<hlc>/<device>"`; `None` for a malformed one.
fn wall_ms(stamp: &str) -> Option<i64> {
    let hlc = Hlc::parse(stamp.get(..21)?)?;
    Some(i64::try_from(hlc.wall_ms).unwrap_or(i64::MAX))
}

/// Whether each live column of the board holds finished tasks, by name key (a move names its columns as they were).
fn done_columns(conn: &Connection, ws: &str) -> Result<HashMap<String, bool>> {
    let mut stmt = conn.prepare_cached(
        "SELECT name, done FROM board_columns WHERE workspace_id = ?1 AND deleted = 0",
    )?;
    let rows = stmt.query_map([ws], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0))
    })?;
    let mut out = HashMap::new();
    for r in rows {
        let (name, done) = r?;
        // Two columns of one name: a move to either reads as done if one of them is.
        *out.entry(name_key(&name)).or_insert(false) |= done;
    }
    Ok(out)
}

/// The task `id` as a report shows it, without events; `None` when it is gone.
fn task_header(conn: &Connection, id: &str) -> Result<Option<TaskActivity>> {
    Ok(conn
        .prepare_cached(
            "SELECT t.id, t.number, coalesce(w.code, ''), t.title, coalesce(c.name, ''), coalesce(c.done, 0),
                    ty.name, ty.color, t.deleted, coalesce(c.color, 'pencil')
             FROM board_tasks t
             LEFT JOIN board_columns c ON c.id = t.column_id
             LEFT JOIN workspaces w ON w.id = t.workspace_id
             LEFT JOIN board_task_types ty ON ty.id = t.type_id AND ty.deleted = 0
             WHERE t.id = ?1",
        )?
        .query_row([id], |r| {
            let number: Option<i64> = r.get(1)?;
            let board_code: String = r.get(2)?;
            Ok(TaskActivity {
                id: r.get(0)?,
                code: task_code(&board_code, number),
                title: r.get(3)?,
                column_name: r.get(4)?,
                column_color: r.get(9)?,
                column_done: r.get::<_, i64>(5)? != 0,
                type_name: r.get(6)?,
                type_color: r.get(7)?,
                deleted: r.get::<_, i64>(8)? != 0,
                events: Vec::new(),
            })
        })
        .optional()?)
}

/// Joins edits that follow one another within [`EDIT_MERGE_MS`] (nothing else between them) into one, at the time of
/// the last; each field named once, in the order first named.
fn merge_edits(events: Vec<ActivityEvent>) -> Vec<ActivityEvent> {
    let mut out: Vec<ActivityEvent> = Vec::with_capacity(events.len());
    for e in events {
        if let (
            Some(ActivityEvent::Edited {
                at: prev_at,
                fields: prev_fields,
                custom_fields: prev_custom,
            }),
            ActivityEvent::Edited {
                at,
                fields,
                custom_fields,
            },
        ) = (out.last_mut(), &e)
        {
            if *at - *prev_at <= EDIT_MERGE_MS {
                *prev_at = *at;
                for f in fields {
                    if !prev_fields.contains(f) {
                        prev_fields.push(f.clone());
                    }
                }
                for f in custom_fields {
                    if !prev_custom.contains(f) {
                        prev_custom.push(f.clone());
                    }
                }
                continue;
            }
        }
        out.push(e);
    }
    // The task's own fields in their usual order, whatever order the edits came in.
    for e in &mut out {
        if let ActivityEvent::Edited { fields, .. } = e {
            fields.sort_by_key(|f| EDITED_FIELDS.iter().position(|(_, n)| n == f));
        }
    }
    out
}

#[cfg(test)]
mod tests;
