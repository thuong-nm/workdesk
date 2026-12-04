//! Copying the local profile into an account database (`docs/sync-protocol.md` → Copying local data into an
//! account, D28).
//!
//! Columns, types and people are matched **by name** (trimmed, case-insensitive: [`crate::text::name_key`])
//! against the account's live rows, custom fields by name and kind; a match reuses the account's row, anything else is
//! copied with its own id. Custom field values go to the account's field (options matched by name).
//! Tasks, their updates, notes, drawings and their elements keep their ids (trash included), so a repeated copy never
//! duplicates anything — and a task, update, note or drawing the account deleted for good (a purge pulled by the same sync cycle, or one waiting in
//! `sync_purged`) is never copied back (nor the updates of such a task): the copy would carry a newer HLC than the purge and resurrect it everywhere. The copy is made of
//! ordinary writes in one transaction, stamped (and so pushed) by the triggers; the local database is only read.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::merge::PurgedIds;
use super::state;
use crate::board::{CarriedValue, Matched, TargetFields, DEFAULT_COLUMNS, DEFAULT_TYPES};
use crate::text::name_key;
use crate::{sortkey, Error, Result, Store};

/// What the local profile holds (the "copy your data?" prompt; `docs/ipc.md` → `localSummary`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSummary {
    /// Tasks, trash included.
    pub tasks: u64,
    /// Live columns.
    pub columns: u64,
    /// Live task types.
    pub types: u64,
    /// People.
    pub people: u64,
    /// Live notes (not counting the trash).
    pub notes: u64,
    /// Live drawings (not counting the trash).
    pub drawings: u64,
    /// The live columns or types are not the default set (by name).
    #[serde(skip)]
    pub custom_board: bool,
}

impl LocalSummary {
    /// The contract's "has data" rule: at least one task (trash included), person, live note or live drawing, or
    /// columns / types other than the default set.
    pub fn has_data(&self) -> bool {
        self.tasks > 0
            || self.people > 0
            || self.notes > 0
            || self.drawings > 0
            || self.custom_board
    }
}

/// What a copy did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub columns_copied: usize,
    /// Columns that matched one of the account's (by name, or the same id from an earlier copy).
    pub columns_merged: usize,
    pub types_copied: usize,
    pub types_merged: usize,
    pub people_copied: usize,
    pub people_merged: usize,
    pub tasks_copied: usize,
    /// Tasks whose id the account already has (left alone).
    pub tasks_skipped: usize,
    /// Tasks the account deleted for good (left out, so they don't come back).
    pub tasks_purged: usize,
    pub notes_copied: usize,
    /// Notes whose id the account already has (left alone).
    pub notes_skipped: usize,
    /// Notes the account deleted for good (left out, so they don't come back).
    pub notes_purged: usize,
    pub updates_copied: usize,
    /// Task updates whose id the account already has (left alone).
    pub updates_skipped: usize,
    /// Task updates the account deleted for good, or whose task it deleted for good (left out).
    pub updates_purged: usize,
    /// Custom fields copied (with their own id).
    pub fields_copied: usize,
    /// Custom fields that matched one of the account's (same name and kind).
    pub fields_merged: usize,
    /// Custom field values copied (to tasks the account has; a value it already has is left alone).
    pub values_copied: usize,
    pub drawings_copied: usize,
    /// Drawings whose id the account already has (left alone, with their elements).
    pub drawings_skipped: usize,
    /// Drawings the account deleted for good (left out with their elements, so they don't come back).
    pub drawings_purged: usize,
    pub elements_copied: usize,
}

fn count(conn: &Connection, sql: &str, ws: &str) -> Result<u64> {
    let n: i64 = conn.query_row(sql, [ws], |r| r.get(0))?;
    Ok(n.max(0) as u64)
}

fn live_name_keys(conn: &Connection, table: &str, ws: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT name FROM {table} WHERE workspace_id = ?1 AND deleted = 0"
    ))?;
    let rows = stmt.query_map([ws], |r| r.get::<_, String>(0))?;
    let mut keys: Vec<String> = rows
        .map(|n| n.map(|n| name_key(&n)))
        .collect::<rusqlite::Result<_>>()?;
    keys.sort_unstable();
    keys.dedup();
    Ok(keys)
}

fn default_keys(defaults: &[(&str, &str)]) -> Vec<String> {
    let mut keys: Vec<String> = defaults.iter().map(|(n, _)| name_key(n)).collect();
    keys.sort_unstable();
    keys
}

/// Counts what the local profile holds and whether it is worth copying ([`LocalSummary::has_data`]).
pub fn local_summary(local: &Store) -> Result<LocalSummary> {
    let conn = local.conn();
    let ws = local.workspace_id();
    let custom_board = live_name_keys(conn, "board_columns", ws)? != default_keys(DEFAULT_COLUMNS)
        || live_name_keys(conn, "board_task_types", ws)? != default_keys(DEFAULT_TYPES)
        || count(
            conn,
            "SELECT count(*) FROM board_fields WHERE workspace_id = ?1 AND deleted = 0",
            ws,
        )? > 0;
    Ok(LocalSummary {
        tasks: count(
            conn,
            "SELECT count(*) FROM board_tasks WHERE workspace_id = ?1",
            ws,
        )?,
        columns: count(
            conn,
            "SELECT count(*) FROM board_columns WHERE workspace_id = ?1 AND deleted = 0",
            ws,
        )?,
        types: count(
            conn,
            "SELECT count(*) FROM board_task_types WHERE workspace_id = ?1 AND deleted = 0",
            ws,
        )?,
        people: count(
            conn,
            "SELECT count(*) FROM people WHERE workspace_id = ?1 AND deleted = 0",
            ws,
        )?,
        notes: count(
            conn,
            "SELECT count(*) FROM notes WHERE workspace_id = ?1 AND deleted = 0",
            ws,
        )?,
        drawings: count(
            conn,
            "SELECT count(*) FROM drawings WHERE workspace_id = ?1 AND deleted = 0",
            ws,
        )?,
        custom_board,
    })
}

/// Asks for (or cancels) a copy of the local profile into this account database, run by the sync engine right
/// after the first successful pull (`pending_import = "local"`).
pub fn set_pending_import(account: &mut Store, pending: bool) -> Result<()> {
    account.write(|tx| {
        if pending {
            state::set(tx, state::PENDING_IMPORT, state::IMPORT_LOCAL)
        } else {
            state::remove(tx, state::PENDING_IMPORT)
        }
    })
}

/// Whether a copy of the local profile is waiting to run in this account database.
pub fn pending_import(account: &Store) -> Result<bool> {
    Ok(state::get(account.conn(), state::PENDING_IMPORT)?.as_deref() == Some(state::IMPORT_LOCAL))
}

struct NamedRow {
    id: String,
    name: String,
    color: String,
    /// A column's done flag (`false` for the other tables).
    done: bool,
    created_at: i64,
    updated_at: i64,
}

struct LocalTask {
    id: String,
    column_id: String,
    title: String,
    type_id: Option<String>,
    source: String,
    description: String,
    sort_key: String,
    start_date: Option<String>,
    due_date: Option<String>,
    priority: Option<String>,
    source_detail: String,
    created_by: String,
    created_at: i64,
    updated_at: i64,
    deleted: bool,
    assignees: Vec<String>,
}

struct LocalNote {
    id: String,
    title: String,
    body: String,
    pinned: i64,
    created_at: i64,
    updated_at: i64,
    deleted: i64,
}

struct LocalUpdate {
    id: String,
    task_id: String,
    at: i64,
    text: String,
    author: String,
    created_at: i64,
    updated_at: i64,
    deleted: i64,
    kind: String,
    from_column: String,
    to_column: String,
}

struct LocalDrawing {
    id: String,
    title: String,
    pinned: i64,
    created_at: i64,
    updated_at: i64,
    deleted: i64,
}

/// A drawing element as stored (every column but the workspace and the sync columns).
struct LocalElement {
    id: String,
    drawing_id: String,
    created_at: i64,
    updated_at: i64,
    deleted: i64,
    kind: String,
    shape: String,
    sort_key: String,
    group_id: String,
    geometry: String,
    style: String,
    text: String,
    binding: String,
}

struct LocalData {
    columns: Vec<NamedRow>,
    types: Vec<NamedRow>,
    people: Vec<NamedRow>,
    tasks: Vec<LocalTask>,
    notes: Vec<LocalNote>,
    updates: Vec<LocalUpdate>,
    /// The active custom fields.
    fields: Vec<crate::board::Field>,
    /// The non-empty values of the active fields, by task.
    values: Vec<(String, Vec<CarriedValue>)>,
    drawings: Vec<LocalDrawing>,
    /// Every element of those drawings, erased ones included (an undo may still bring them back).
    elements: Vec<LocalElement>,
}

fn read_named(conn: &Connection, table: &str, ws: &str, has_color: bool) -> Result<Vec<NamedRow>> {
    let (color, order) = if has_color {
        ("color", "sort_key, id")
    } else {
        ("''", "created_at, id")
    };
    let done = if table == "board_columns" {
        "done"
    } else {
        "0"
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT id, name, {color}, created_at, updated_at, {done} FROM {table}
         WHERE workspace_id = ?1 AND deleted = 0 ORDER BY {order}"
    ))?;
    let rows = stmt.query_map([ws], |r| {
        Ok(NamedRow {
            id: r.get(0)?,
            name: r.get(1)?,
            color: r.get(2)?,
            created_at: r.get(3)?,
            updated_at: r.get(4)?,
            done: r.get::<_, i64>(5)? != 0,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn read_local(local: &Store) -> Result<LocalData> {
    let conn = local.conn();
    let ws = local.workspace_id();
    let mut assignees: HashMap<String, Vec<String>> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT task_id, person_id FROM board_task_assignees ORDER BY task_id, position, person_id",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (task, person) = row?;
            assignees.entry(task).or_default().push(person);
        }
    }
    let tasks = {
        let mut stmt = conn.prepare(
            "SELECT id, column_id, title, type_id, source, description, sort_key, created_at, updated_at, deleted,
                    start_date, due_date, priority, source_detail, created_by
             FROM board_tasks WHERE workspace_id = ?1 ORDER BY deleted, column_id, sort_key, id",
        )?;
        let rows = stmt.query_map([ws], |r| {
            Ok(LocalTask {
                id: r.get(0)?,
                column_id: r.get(1)?,
                title: r.get(2)?,
                type_id: r.get(3)?,
                source: r.get(4)?,
                description: r.get(5)?,
                sort_key: r.get(6)?,
                created_at: r.get(7)?,
                updated_at: r.get(8)?,
                deleted: r.get::<_, i64>(9)? != 0,
                start_date: r.get(10)?,
                due_date: r.get(11)?,
                priority: r.get(12)?,
                source_detail: r.get(13)?,
                created_by: r.get(14)?,
                assignees: Vec::new(),
            })
        })?;
        let mut tasks: Vec<LocalTask> = rows.collect::<rusqlite::Result<_>>()?;
        for t in &mut tasks {
            t.assignees = assignees.remove(&t.id).unwrap_or_default();
        }
        tasks
    };
    let notes = {
        let mut stmt = conn.prepare(
            "SELECT id, title, body, pinned, created_at, updated_at, deleted
             FROM notes WHERE workspace_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([ws], |r| {
            Ok(LocalNote {
                id: r.get(0)?,
                title: r.get(1)?,
                body: r.get(2)?,
                pinned: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
                deleted: r.get(6)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let updates = {
        let mut stmt = conn.prepare(
            "SELECT id, task_id, at, text, author, created_at, updated_at, deleted, kind, from_column, to_column
             FROM board_task_updates WHERE workspace_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([ws], |r| {
            Ok(LocalUpdate {
                id: r.get(0)?,
                task_id: r.get(1)?,
                at: r.get(2)?,
                text: r.get(3)?,
                author: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
                deleted: r.get(7)?,
                kind: r.get(8)?,
                from_column: r.get(9)?,
                to_column: r.get(10)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let drawings = {
        let mut stmt = conn.prepare(
            "SELECT id, title, pinned, created_at, updated_at, deleted
             FROM drawings WHERE workspace_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([ws], |r| {
            Ok(LocalDrawing {
                id: r.get(0)?,
                title: r.get(1)?,
                pinned: r.get(2)?,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
                deleted: r.get(5)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let elements = {
        let mut stmt = conn.prepare(
            "SELECT id, drawing_id, created_at, updated_at, deleted, kind, shape, sort_key, group_id, geometry,
                 style, text, binding
             FROM drawing_elements WHERE workspace_id = ?1 ORDER BY drawing_id, sort_key, id",
        )?;
        let rows = stmt.query_map([ws], |r| {
            Ok(LocalElement {
                id: r.get(0)?,
                drawing_id: r.get(1)?,
                created_at: r.get(2)?,
                updated_at: r.get(3)?,
                deleted: r.get(4)?,
                kind: r.get(5)?,
                shape: r.get(6)?,
                sort_key: r.get(7)?,
                group_id: r.get(8)?,
                geometry: r.get(9)?,
                style: r.get(10)?,
                text: r.get(11)?,
                binding: r.get(12)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut values = Vec::new();
    for t in &tasks {
        let carried = crate::board::values_to_carry(conn, &t.id)?;
        if !carried.is_empty() {
            values.push((t.id.clone(), carried));
        }
    }
    Ok(LocalData {
        fields: crate::board::list_fields(local, None, false)?,
        values,
        columns: read_named(conn, "board_columns", ws, true)?,
        types: read_named(conn, "board_task_types", ws, true)?,
        people: read_named(conn, "people", ws, false)?,
        tasks,
        notes,
        updates,
        drawings,
        elements,
    })
}

fn exists(conn: &Connection, table: &str, id: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            &format!("SELECT 1 FROM {table} WHERE id = ?1"),
            [id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Live rows of the account by name key (the first one in list order wins), and the last sort key.
fn account_names(
    conn: &Connection,
    table: &str,
    ws: &str,
    sorted: bool,
) -> Result<(HashMap<String, String>, Option<String>)> {
    let order = if sorted {
        "sort_key, id"
    } else {
        "created_at, id"
    };
    let key = if sorted { "sort_key" } else { "''" };
    let mut stmt = conn.prepare(&format!(
        "SELECT id, name, {key} FROM {table} WHERE workspace_id = ?1 AND deleted = 0 ORDER BY {order}"
    ))?;
    let rows = stmt.query_map([ws], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut by_name = HashMap::new();
    let mut last = None;
    for row in rows {
        let (id, name, key) = row?;
        by_name.entry(name_key(&name)).or_insert(id);
        last = Some(key);
    }
    Ok((by_name, last.filter(|k| sortkey::is_valid(k))))
}

/// Matches or copies columns / types (`sorted` tables, appended at the end in local order) or people.
fn merge_named(
    conn: &Connection,
    table: &str,
    ws: &str,
    rows: &[NamedRow],
    sorted: bool,
    copied: &mut usize,
    merged: &mut usize,
) -> Result<HashMap<String, String>> {
    let (mut by_name, mut last_key) = account_names(conn, table, ws, sorted)?;
    let mut map = HashMap::new();
    for row in rows {
        let k = name_key(&row.name);
        if let Some(id) = by_name.get(&k) {
            map.insert(row.id.clone(), id.clone());
            *merged += 1;
            continue;
        }
        if exists(conn, table, &row.id)? {
            // Copied before and renamed or deleted in the account since: keep pointing at it.
            map.insert(row.id.clone(), row.id.clone());
            *merged += 1;
            continue;
        }
        if sorted {
            let key = sortkey::between(last_key.as_deref(), None)?;
            if table == "board_columns" {
                // A column keeps its done flag.
                conn.execute(
                    "INSERT INTO board_columns (id, workspace_id, created_at, updated_at, name, color, sort_key, done)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        row.id,
                        ws,
                        row.created_at,
                        row.updated_at,
                        row.name,
                        row.color,
                        key,
                        row.done
                    ],
                )?;
            } else {
                conn.execute(
                    &format!(
                        "INSERT INTO {table} (id, workspace_id, created_at, updated_at, name, color, sort_key)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
                    ),
                    params![
                        row.id,
                        ws,
                        row.created_at,
                        row.updated_at,
                        row.name,
                        row.color,
                        key
                    ],
                )?;
            }
            last_key = Some(key);
        } else {
            conn.execute(
                &format!(
                    "INSERT INTO {table} (id, workspace_id, created_at, updated_at, name)
                     VALUES (?1, ?2, ?3, ?4, ?5)"
                ),
                params![row.id, ws, row.created_at, row.updated_at, row.name],
            )?;
        }
        by_name.insert(k, row.id.clone());
        map.insert(row.id.clone(), row.id.clone());
        *copied += 1;
    }
    Ok(map)
}

/// Whether a purge of this row of `entity` waits in `sync_purged` (deleted for good here, not pushed yet).
fn purged_here(conn: &Connection, entity: &str, id: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM sync_purged WHERE entity = ?1 AND id = ?2",
            [entity, id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// `purged`: ids of the tasks, notes and task updates the account deleted for good, as the apply step of this cycle
/// saw them.
fn copy_into(
    conn: &Connection,
    ws: &str,
    src: &LocalData,
    purged: &PurgedIds,
) -> Result<ImportReport> {
    let mut r = ImportReport::default();
    let columns = merge_named(
        conn,
        "board_columns",
        ws,
        &src.columns,
        true,
        &mut r.columns_copied,
        &mut r.columns_merged,
    )?;
    let types = merge_named(
        conn,
        "board_task_types",
        ws,
        &src.types,
        true,
        &mut r.types_copied,
        &mut r.types_merged,
    )?;
    let people = merge_named(
        conn,
        "people",
        ws,
        &src.people,
        false,
        &mut r.people_copied,
        &mut r.people_merged,
    )?;
    let default_column = crate::board::default_column_id(conn, ws)?;
    // The copies are numbered after the account board's tasks, in the order they were created (D119).
    let mut numbers: HashMap<&str, i64> = HashMap::new();
    {
        let mut by_age: Vec<&LocalTask> = src.tasks.iter().collect();
        by_age.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        let first = crate::board::next_number(conn, ws)?;
        for (number, t) in (first..).zip(by_age) {
            numbers.insert(t.id.as_str(), number);
        }
    }
    for t in &src.tasks {
        if exists(conn, "board_tasks", &t.id)? {
            r.tasks_skipped += 1;
            continue;
        }
        if purged.tasks.contains(&t.id) || purged_here(conn, "board_tasks", &t.id)? {
            r.tasks_purged += 1;
            continue;
        }
        // A task whose local column is gone (it can only be in the trash) goes to the default column.
        let column = columns
            .get(&t.column_id)
            .or(default_column.as_ref())
            .cloned()
            .ok_or_else(|| {
                Error::Invalid(
                    "The account's board has no column to copy the local tasks into. Create a column first."
                        .into(),
                )
            })?;
        let type_id = t.type_id.as_ref().and_then(|ty| types.get(ty)).cloned();
        let key = if t.deleted && sortkey::is_valid(&t.sort_key) {
            t.sort_key.clone()
        } else {
            crate::board::bottom_task_key(conn, ws, &column, None)?
        };
        conn.execute(
            "INSERT INTO board_tasks (id, workspace_id, created_at, updated_at, deleted, column_id, title, type_id,
                                      source, description, sort_key, start_date, due_date, priority, number,
                                      source_detail, created_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                t.id,
                ws,
                t.created_at,
                t.updated_at,
                i64::from(t.deleted),
                column,
                t.title,
                type_id,
                t.source,
                t.description,
                key,
                t.start_date,
                t.due_date,
                t.priority,
                numbers.get(t.id.as_str()).copied(),
                t.source_detail,
                t.created_by
            ],
        )?;
        let mut position = 0i64;
        let mut seen: Vec<&str> = Vec::new();
        for person in t.assignees.iter().filter_map(|p| people.get(p)) {
            if seen.contains(&person.as_str()) {
                continue;
            }
            seen.push(person);
            conn.execute(
                "INSERT INTO board_task_assignees (task_id, person_id, position) VALUES (?1, ?2, ?3)",
                params![t.id, person, position],
            )?;
            position += 1;
        }
        r.tasks_copied += 1;
    }
    for n in &src.notes {
        if exists(conn, "notes", &n.id)? {
            r.notes_skipped += 1;
            continue;
        }
        if purged.notes.contains(&n.id) || purged_here(conn, "notes", &n.id)? {
            r.notes_purged += 1;
            continue;
        }
        conn.execute(
            "INSERT INTO notes (id, workspace_id, created_at, updated_at, deleted, title, body, pinned)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                n.id,
                ws,
                n.created_at,
                n.updated_at,
                n.deleted,
                n.title,
                n.body,
                n.pinned
            ],
        )?;
        r.notes_copied += 1;
    }
    // Drawings, then their elements: an element is copied only with its drawing (a drawing the account already has
    // keeps its own elements; one it deleted for good stays deleted, elements included).
    let mut copied_drawings: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for d in &src.drawings {
        if exists(conn, "drawings", &d.id)? {
            r.drawings_skipped += 1;
            continue;
        }
        if purged.drawings.contains(&d.id) || purged_here(conn, "drawings", &d.id)? {
            r.drawings_purged += 1;
            continue;
        }
        conn.execute(
            "INSERT INTO drawings (id, workspace_id, created_at, updated_at, deleted, title, pinned)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                d.id,
                ws,
                d.created_at,
                d.updated_at,
                d.deleted,
                d.title,
                d.pinned
            ],
        )?;
        copied_drawings.insert(&d.id);
        r.drawings_copied += 1;
    }
    for e in &src.elements {
        if !copied_drawings.contains(e.drawing_id.as_str())
            || exists(conn, "drawing_elements", &e.id)?
            || purged.elements.contains(&e.id)
            || purged_here(conn, "drawing_elements", &e.id)?
        {
            continue;
        }
        conn.execute(
            "INSERT INTO drawing_elements (id, workspace_id, drawing_id, created_at, updated_at, deleted, kind,
                 shape, sort_key, group_id, geometry, style, text, binding)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                e.id,
                ws,
                e.drawing_id,
                e.created_at,
                e.updated_at,
                e.deleted,
                e.kind,
                e.shape,
                e.sort_key,
                e.group_id,
                e.geometry,
                e.style,
                e.text,
                e.binding
            ],
        )?;
        r.elements_copied += 1;
    }
    for u in &src.updates {
        if exists(conn, "board_task_updates", &u.id)? {
            r.updates_skipped += 1;
            continue;
        }
        // Its task is in the account unless the account deleted it for good (then it was left out above).
        let task_here = conn
            .query_row(
                "SELECT 1 FROM board_tasks WHERE id = ?1 AND workspace_id = ?2",
                [&u.task_id, ws],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !task_here
            || purged.updates.contains(&u.id)
            || purged_here(conn, "board_task_updates", &u.id)?
        {
            r.updates_purged += 1;
            continue;
        }
        conn.execute(
            "INSERT INTO board_task_updates (id, workspace_id, task_id, at, text, author, created_at, updated_at,
                                             deleted, kind, from_column, to_column)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                u.id,
                ws,
                u.task_id,
                u.at,
                u.text,
                u.author,
                u.created_at,
                u.updated_at,
                u.deleted,
                u.kind,
                u.from_column,
                u.to_column
            ],
        )?;
        r.updates_copied += 1;
    }
    // Custom fields: matched by name and kind (a field whose name the account uses for another kind is left out, with
    // its values), else copied with their own id; then the values of the tasks the account has.
    let mut fields = TargetFields::of(conn, ws)?;
    for f in &src.fields {
        match fields.ensure(conn, f, Some(&f.id))? {
            Matched::Existing(_) => r.fields_merged += 1,
            Matched::Created(_) => r.fields_copied += 1,
            Matched::None => {}
        }
    }
    for (task, values) in &src.values {
        if exists(conn, "board_tasks", task)? {
            r.values_copied += fields.carry(conn, task, values)?;
        }
    }
    Ok(r)
}

/// Copies the local profile into an account database (see the module docs) and clears `pending_import`, in one
/// transaction of ordinary (stamped) writes. Copying again only adds what is new.
pub fn copy_local_into_account(local: &Store, account: &mut Store) -> Result<ImportReport> {
    copy_local(local, account, &PurgedIds::default())
}

/// [`copy_local_into_account`], also leaving out the tasks and notes in `purged` (see
/// [`ImportReport::tasks_purged`], [`ImportReport::notes_purged`]).
fn copy_local(local: &Store, account: &mut Store, purged: &PurgedIds) -> Result<ImportReport> {
    if account.account_workspace_id()?.is_none() {
        return Err(Error::Invalid(
            "Local data can only be copied into an account's database.".into(),
        ));
    }
    if local.account_workspace_id()?.is_some() {
        return Err(Error::Invalid(
            "Only the local profile can be copied into an account.".into(),
        ));
    }
    let src = read_local(local)?;
    let ws = account.workspace_id().to_string();
    let report = account.write(|tx| {
        let report = copy_into(tx, &ws, &src, purged)?;
        state::remove(tx, state::PENDING_IMPORT)?;
        Ok(report)
    })?;
    tracing::info!(?report, "copied the local profile into the account");
    Ok(report)
}

/// Runs a pending copy of the local profile at `local_db` (the sync engine, after the first successful pull).
/// `purged`: the tasks and notes whose purge the apply step of this cycle saw — the first complete pull starts from 0
/// and is applied in one go right before, so it holds every task and note the account deleted for good. A missing
/// local database means there is nothing to copy.
pub(crate) fn run_pending_import(
    account: &mut Store,
    local_db: &Path,
    purged: &PurgedIds,
) -> Result<Option<ImportReport>> {
    if !pending_import(account)? || !state::first_pull_done(account)? {
        return Ok(None);
    }
    if !local_db.exists() {
        set_pending_import(account, false)?;
        return Ok(Some(ImportReport::default()));
    }
    let local = Store::open(local_db)?;
    copy_local(&local, account, purged).map(Some)
}
