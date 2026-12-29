use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};

use super::{
    columns, dates, fields, key_for_position, number_of_code, people, task_code, types,
    valid_priority, NewTask, Person, Position, Task, TaskFilter, TaskPatch,
};
use crate::projects::{board_name, scope};
use crate::search::{self, ObjectKind};
use crate::text::{collapse_spaces, name_key};
use crate::{now_ms, sortkey, Error, Result, Store};

const MAX_TITLE: usize = 300;
/// The longest source detail, in characters (D120).
pub const MAX_SOURCE_DETAIL: usize = 100_000;

const SELECT: &str =
    "SELECT t.id, t.title, t.column_id, c.name, t.type_id, ty.name, ty.color, t.source,
        t.description, t.sort_key, t.created_at, t.updated_at, t.deleted, t.start_date, t.due_date,
        t.workspace_id, t.priority, t.number, t.source_detail, t.created_by, t.created_by_person,
        coalesce(w.code, '')
     FROM board_tasks t
     JOIN board_columns c ON c.id = t.column_id
     LEFT JOIN workspaces w ON w.id = t.workspace_id
     LEFT JOIN board_task_types ty ON ty.id = t.type_id AND ty.deleted = 0";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let type_id: Option<String> = r.get(4)?;
    let type_name: Option<String> = r.get(5)?;
    let number: Option<i64> = r.get(17)?;
    let board_code: String = r.get(21)?;
    Ok(Task {
        id: r.get(0)?,
        project_id: r.get(15)?,
        title: r.get(1)?,
        column_id: r.get(2)?,
        column_name: r.get(3)?,
        // A deleted type reads as no type.
        type_id: type_name.as_ref().and(type_id),
        type_name,
        type_color: r.get(6)?,
        source: r.get(7)?,
        description: r.get(8)?,
        sort_key: r.get(9)?,
        created_at: r.get(10)?,
        updated_at: r.get(11)?,
        deleted: r.get::<_, i64>(12)? != 0,
        start_date: r.get(13)?,
        due_date: r.get(14)?,
        priority: r.get(16)?,
        number,
        code: task_code(&board_code, number),
        source_detail: r.get(18)?,
        created_by: r.get(19)?,
        created_by_person: r.get(20)?,
        assignees: Vec::new(),
        values: Default::default(),
    })
}

/// Assignees of every task in the workspace, in their saved order.
fn assignees_by_task(conn: &Connection, ws: &str) -> Result<HashMap<String, Vec<Person>>> {
    let mut stmt = conn.prepare_cached(
        "SELECT a.task_id, p.id, p.name FROM board_task_assignees a
         JOIN people p ON p.id = a.person_id
         JOIN board_tasks t ON t.id = a.task_id
         WHERE t.workspace_id = ?1
         ORDER BY a.task_id, a.position",
    )?;
    let mut map: HashMap<String, Vec<Person>> = HashMap::new();
    let rows = stmt.query_map([ws], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Person {
                id: r.get(1)?,
                name: r.get(2)?,
                avatar: String::new(),
                member: false,
            },
        ))
    })?;
    for item in rows {
        let (task, person) = item?;
        map.entry(task).or_default().push(person);
    }
    Ok(map)
}

fn assignees_of(conn: &Connection, task_id: &str) -> Result<Vec<Person>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.id, p.name FROM board_task_assignees a JOIN people p ON p.id = a.person_id
         WHERE a.task_id = ?1 ORDER BY a.position",
    )?;
    let rows = stmt.query_map([task_id], |r| {
        Ok(Person {
            id: r.get(0)?,
            name: r.get(1)?,
            avatar: String::new(),
            member: false,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn load(conn: &Connection, id: &str) -> Result<Option<Task>> {
    let mut task = conn
        .query_row(&format!("{SELECT} WHERE t.id = ?1"), [id], row)
        .optional()?;
    if let Some(t) = task.as_mut() {
        t.assignees = assignees_of(conn, &t.id)?;
        let ws = task_workspace(conn, &t.id)?.unwrap_or_default();
        t.values = fields::values_by_task(conn, &ws, Some(&t.id))?
            .remove(&t.id)
            .unwrap_or_default();
    }
    Ok(task)
}

/// The workspace of a task, when it exists.
fn task_workspace(conn: &Connection, id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT workspace_id FROM board_tasks WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?)
}

/// The code of the board `ws` (`""` = none).
fn board_code(conn: &Connection, ws: &str) -> Result<String> {
    Ok(conn
        .prepare_cached("SELECT code FROM workspaces WHERE id = ?1")?
        .query_row([ws], |r| r.get(0))
        .optional()?
        .unwrap_or_default())
}

/// The board whose code a task code starts with (`WEB-11` → the board coded `WEB`), when one is.
fn board_of_code(conn: &Connection, key: &str) -> Result<Option<String>> {
    let Some((prefix, _)) = key.trim().rsplit_once('-') else {
        return Ok(None);
    };
    let ids: Vec<String> = conn
        .prepare_cached("SELECT id FROM workspaces WHERE code <> '' AND upper(code) = upper(?1)")?
        .query_map([prefix.trim()], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(match ids.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    })
}

/// The board (its id) a task code names when it starts with a board's code (`WEB-11` → the board coded `WEB`;
/// D119), so a task can be named by its code alone.
pub fn project_of_task_code(store: &Store, key: &str) -> Result<Option<String>> {
    board_of_code(store.conn(), key)
}

/// The next number on the board `ws` (D119): one above the highest any of its tasks has, trashed ones included, so a
/// number is not given twice here. On a synced board the server keeps it or gives another one.
pub(crate) fn next_number(conn: &Connection, ws: &str) -> Result<i64> {
    Ok(conn
        .prepare_cached(
            "SELECT coalesce(max(number), 0) + 1 FROM board_tasks WHERE workspace_id = ?1",
        )?
        .query_row([ws], |r| r.get(0))?)
}

/// Finds a task of the board `ws` by id (trashed ones included), by code (`WEB-00011`, `WEB-11`, `#11`; D119) or by
/// exact, case-insensitive title (live tasks only). The id of a task on another board is an error that names that
/// board.
pub(crate) fn resolve(conn: &Connection, ws: &str, key: &str) -> Result<Task> {
    let key = key.trim();
    if let Some(t) = load(conn, key)? {
        let home = task_workspace(conn, &t.id)?.unwrap_or_default();
        if home != ws {
            return Err(Error::Invalid(format!(
                "Task \"{}\" is in the project \"{}\", not in \"{}\". Name that project to work on it.",
                t.title,
                board_name(conn, &home)?,
                board_name(conn, ws)?
            )));
        }
        return Ok(t);
    }
    if let Some(number) = number_of_code(&board_code(conn, ws)?, key) {
        let id: Option<String> = conn
            .prepare_cached(
                "SELECT id FROM board_tasks WHERE workspace_id = ?1 AND number = ?2 ORDER BY deleted, created_at, id",
            )?
            .query_row(params![ws, number], |r| r.get(0))
            .optional()?;
        if let Some(id) = id {
            return Ok(load(conn, &id)?.expect("the task exists"));
        }
    }
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE t.workspace_id = ?1 AND t.deleted = 0"
    ))?;
    let k = name_key(key);
    let matches: Vec<Task> = stmt
        .query_map([ws], row)?
        .filter_map(|r| r.ok())
        .filter(|t| name_key(&t.title) == k)
        .collect();
    match matches.len() {
        0 => Err(Error::not_found("task", key, Vec::new())),
        1 => {
            let id = matches.into_iter().next().expect("one match").id;
            Ok(load(conn, &id)?.expect("the task exists"))
        }
        _ => Err(Error::Ambiguous {
            kind: "task",
            query: key.to_string(),
            candidates: matches
                .iter()
                .map(|t| format!("\"{}\" in {} ({})", t.title, t.column_name, t.id))
                .collect(),
        }),
    }
}

/// A task of `project` (`None` = the current project) by id, code or exact title. Without a project, a code that
/// starts with another board's code (`WEB-11`) names a task of that board.
pub fn resolve_task(store: &Store, project: Option<&str>, key: &str) -> Result<Task> {
    let ws = match project {
        None => match board_of_code(store.conn(), key)? {
            Some(ws) => ws,
            None => scope(store.conn(), store.workspace_id(), None)?,
        },
        Some(_) => scope(store.conn(), store.workspace_id(), project)?,
    };
    resolve(store.conn(), &ws, key)
}

pub fn get_task(store: &Store, project: Option<&str>, key: &str) -> Result<Task> {
    resolve_task(store, project, key)
}

/// Live tasks of `project` in board order (column order, then position), filtered.
pub fn list_tasks(store: &Store, project: Option<&str>, filter: &TaskFilter) -> Result<Vec<Task>> {
    let conn = store.conn();
    let ws = scope(conn, store.workspace_id(), project)?;
    let ws = ws.as_str();
    let column = filter
        .column
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|c| columns::resolve(conn, ws, c))
        .transpose()?;
    let task_type = filter
        .task_type
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|t| types::resolve(conn, ws, t))
        .transpose()?;
    let assignee = filter
        .assignee
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|p| people::resolve_existing(conn, ws, p))
        .transpose()?;
    let priority = match filter.priority.as_deref() {
        Some(p) => valid_priority(p)?,
        None => None,
    };
    let matching: Option<HashSet<String>> = match filter.text.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => {
            let mut ids: HashSet<String> = search::matching_ids(conn, ws, ObjectKind::Task, text)?
                .into_iter()
                .collect();
            // A task code finds its task too, and so does its number alone: `86` for `WEB-00086` (D119).
            let number = number_of_code(&board_code(conn, ws)?, text)
                .or_else(|| number_of_code("", &format!("#{text}")));
            if let Some(number) = number {
                let found: Vec<String> = conn
                    .prepare_cached(
                        "SELECT id FROM board_tasks WHERE workspace_id = ?1 AND number = ?2",
                    )?
                    .query_map(params![ws, number], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                ids.extend(found);
            }
            Some(ids)
        }
        _ => None,
    };

    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE t.workspace_id = ?1 AND t.deleted = 0 AND c.deleted = 0
         ORDER BY c.sort_key, c.id, t.sort_key, t.id"
    ))?;
    let mut by_task = assignees_by_task(conn, ws)?;
    let mut values = fields::values_by_task(conn, ws, None)?;
    let mut out = Vec::new();
    for item in stmt.query_map([ws], row)? {
        let mut t = item?;
        if column.as_ref().is_some_and(|c| c.id != t.column_id)
            || task_type
                .as_ref()
                .is_some_and(|ty| t.type_id.as_deref() != Some(ty.id.as_str()))
            || matching.as_ref().is_some_and(|m| !m.contains(&t.id))
            || priority
                .as_ref()
                .is_some_and(|p| t.priority.as_ref() != Some(p))
        {
            continue;
        }
        t.assignees = by_task.remove(&t.id).unwrap_or_default();
        t.values = values.remove(&t.id).unwrap_or_default();
        if assignee
            .as_ref()
            .is_some_and(|p| !t.assignees.iter().any(|a| a.id == p.id))
        {
            continue;
        }
        out.push(t);
        if filter.limit.is_some_and(|l| out.len() >= l) {
            break;
        }
    }
    Ok(out)
}

/// The name `key` stands for in `table`: the name of the row whose id it is, else `key` itself; `None` for a blank key.
fn name_for(conn: &Connection, table: &str, key: Option<&str>) -> Result<Option<String>> {
    let Some(key) = key.map(str::trim).filter(|k| !k.is_empty()) else {
        return Ok(None);
    };
    let name: Option<String> = conn
        .prepare_cached(&format!("SELECT name FROM {table} WHERE id = ?1"))?
        .query_row([key], |r| r.get(0))
        .optional()?;
    Ok(Some(name.unwrap_or_else(|| key.to_string())))
}

/// The id of the live row of `table` on board `ws` named `name` (case-insensitive), if any.
fn id_named(conn: &Connection, table: &str, ws: &str, name: &str) -> Result<Option<String>> {
    let k = name_key(name);
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT id, name FROM {table} WHERE workspace_id = ?1 AND deleted = 0 ORDER BY id"
    ))?;
    let rows = stmt.query_map([ws], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (id, n) = row?;
        if name_key(&n) == k {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Live tasks of every board of the database — what My Board shows: the personal board first, then the projects
/// (oldest first), each in board order. `filter.projects` keeps only the boards it names (ids, codes or names). A
/// column, type or person in the filter is matched by name on each board (an id stands for its own name), so a board
/// without one of that name has no task in the result.
pub fn list_all_tasks(store: &Store, filter: &TaskFilter) -> Result<Vec<Task>> {
    let conn = store.conn();
    let personal = store.workspace_id();
    let named: Vec<&str> = filter
        .projects
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    let boards: Vec<String> = if named.is_empty() {
        crate::projects::board_ids(conn, personal)?
    } else {
        let mut ids: Vec<String> = Vec::new();
        for key in named {
            let id = scope(conn, personal, Some(key))?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    };
    let column = name_for(conn, "board_columns", filter.column.as_deref())?;
    let task_type = name_for(conn, "board_task_types", filter.task_type.as_deref())?;
    let assignee = name_for(conn, "people", filter.assignee.as_deref())?;
    let mut out = Vec::new();
    'boards: for ws in boards {
        let mut on_board = TaskFilter {
            text: filter.text.clone(),
            priority: filter.priority.clone(),
            ..Default::default()
        };
        for (table, name, slot) in [
            ("board_columns", &column, &mut on_board.column),
            ("board_task_types", &task_type, &mut on_board.task_type),
            ("people", &assignee, &mut on_board.assignee),
        ] {
            if let Some(name) = name {
                match id_named(conn, table, &ws, name)? {
                    Some(id) => *slot = Some(id),
                    None => continue 'boards,
                }
            }
        }
        out.extend(list_tasks(store, Some(&ws), &on_board)?);
        if let Some(limit) = filter.limit {
            if out.len() >= limit {
                out.truncate(limit);
                break;
            }
        }
    }
    Ok(out)
}

/// Tasks in `project`'s trash, most recently deleted first.
pub fn list_trash(store: &Store, project: Option<&str>) -> Result<Vec<Task>> {
    let conn = store.conn();
    let ws = scope(conn, store.workspace_id(), project)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE t.workspace_id = ?1 AND t.deleted = 1 ORDER BY t.updated_at DESC, t.id"
    ))?;
    let mut by_task = assignees_by_task(conn, &ws)?;
    let mut values = fields::values_by_task(conn, &ws, None)?;
    let rows = stmt.query_map([&ws], row)?;
    rows.map(|r| {
        let mut t = r?;
        t.assignees = by_task.remove(&t.id).unwrap_or_default();
        t.values = values.remove(&t.id).unwrap_or_default();
        Ok(t)
    })
    .collect()
}

/// When each task in `project`'s trash went there (ms since the epoch, by task id): the wall time of the HLC that
/// stamped its `deleted` flag (its `field_hlcs` entry, else the row's own stamp; `docs/sync-protocol.md` → Local
/// schema). A task trashed on another device therefore keeps that device's time, and a later change to a trashed
/// task does not move it. A row that was never stamped has no entry: its `updated_at` is the best answer then.
pub fn trashed_at(store: &Store, project: Option<&str>) -> Result<HashMap<String, i64>> {
    let ws = scope(store.conn(), store.workspace_id(), project)?;
    deleted_stamps(store.conn(), &ws, "board_tasks")
}

/// The wall time (ms) of the stamp of the `deleted` flag of each soft-deleted row of `table` (a synced table with
/// `field_hlcs`) on the board `ws`, by id; see [`trashed_at`].
pub(crate) fn deleted_stamps(
    conn: &Connection,
    ws: &str,
    table: &str,
) -> Result<HashMap<String, i64>> {
    use crate::sync::{codec, fields::DELETED, Hlc};
    let Some(spec) = codec::spec(table) else {
        return Ok(HashMap::new());
    };
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT id, hlc, device_id, field_hlcs FROM {table} WHERE workspace_id = ?1 AND deleted = 1"
    ))?;
    let rows = stmt.query_map([ws], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut out = HashMap::new();
    for r in rows {
        let (id, hlc, device_id, field_hlcs) = r?;
        let stamp = codec::row_fields(spec, &field_hlcs, &hlc, &device_id).remove(DELETED);
        if let Some(h) = stamp
            .as_deref()
            .and_then(|s| s.get(..21))
            .and_then(Hlc::parse)
        {
            out.insert(id, i64::try_from(h.wall_ms).unwrap_or(i64::MAX));
        }
    }
    Ok(out)
}

/// Source values already used on `project`'s board, most recent first (suggestions for the Source field).
pub fn list_sources(store: &Store, project: Option<&str>, limit: usize) -> Result<Vec<String>> {
    let ws = scope(store.conn(), store.workspace_id(), project)?;
    let mut stmt = store.conn().prepare_cached(
        "SELECT source FROM board_tasks WHERE workspace_id = ?1 AND source <> ''
         GROUP BY source ORDER BY MAX(updated_at) DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![ws, limit as i64], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Sort keys of the live tasks in `column_id` except `skip`, in order.
fn ordered_keys(
    conn: &Connection,
    column_id: &str,
    skip: Option<&str>,
) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, sort_key FROM board_tasks WHERE column_id = ?1 AND deleted = 0 ORDER BY sort_key, id",
    )?;
    let rows = stmt.query_map([column_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(id, _)| Some(id.as_str()) != skip)
        .collect())
}

/// A sort key for `position` in a column, re-spreading the column first if its keys got too long.
pub(crate) fn key_at(
    conn: &Connection,
    _ws: &str,
    column_id: &str,
    skip: Option<&str>,
    position: &Position,
) -> Result<String> {
    let ordered = ordered_keys(conn, column_id, skip)?;
    if let Some(k) = key_for_position(&ordered, position, "task")? {
        return Ok(k);
    }
    for ((id, _), key) in ordered.iter().zip(sortkey::spread(ordered.len())) {
        conn.execute(
            "UPDATE board_tasks SET sort_key = ?2 WHERE id = ?1",
            params![id, key],
        )?;
    }
    let ordered = ordered_keys(conn, column_id, skip)?;
    key_for_position(&ordered, position, "task")?
        .ok_or_else(|| Error::Invalid("could not compute a task position".into()))
}

/// A source detail as stored (D120): Markdown, at most [`MAX_SOURCE_DETAIL`] characters; blank = none.
fn valid_source_detail(text: &str) -> Result<String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    if text.chars().count() > MAX_SOURCE_DETAIL {
        return Err(Error::Invalid(format!(
            "A source detail can be at most {MAX_SOURCE_DETAIL} characters; keep the part that matters and link the \
             rest from the source."
        )));
    }
    Ok(text.to_string())
}

fn valid_title(title: &str) -> Result<String> {
    let title = collapse_spaces(title);
    if title.is_empty() {
        return Err(Error::Invalid("A task needs a title.".into()));
    }
    if title.chars().count() > MAX_TITLE {
        return Err(Error::Invalid(format!(
            "Titles can be at most {MAX_TITLE} characters; put the details in the description."
        )));
    }
    Ok(title)
}

/// `Some(type id)`, or `None` for "no type" (empty string).
fn type_id(conn: &Connection, ws: &str, key: &str) -> Result<Option<String>> {
    if key.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(types::resolve(conn, ws, key)?.id))
    }
}

fn set_assignees(conn: &Connection, ws: &str, task_id: &str, names: &[String]) -> Result<()> {
    let current: Vec<String> = assignees_of(conn, task_id)?
        .into_iter()
        .map(|p| p.id)
        .collect();
    let people = people::resolve_or_create(conn, ws, names, &current)?;
    write_assignees(conn, task_id, &people)
}

/// The assignees a task moved to the board `ws` keeps: on a project, the people named like one of its members (D123);
/// on the personal board, everyone (people are created for names it lacks).
fn carried_assignees(conn: &Connection, ws: &str, names: &[String]) -> Result<Vec<Person>> {
    let mut out = Vec::new();
    for name in names {
        match people::resolve_or_create(conn, ws, std::slice::from_ref(name), &[]) {
            Ok(found) => {
                for p in found {
                    if !out.iter().any(|o: &Person| o.id == p.id) {
                        out.push(p);
                    }
                }
            }
            Err(Error::Invalid(_)) if crate::projects::is_project(conn, ws)? => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

fn write_assignees(conn: &Connection, task_id: &str, people: &[Person]) -> Result<()> {
    conn.execute(
        "DELETE FROM board_task_assignees WHERE task_id = ?1",
        [task_id],
    )?;
    for (i, p) in people.iter().enumerate() {
        conn.execute(
            "INSERT INTO board_task_assignees (task_id, person_id, position) VALUES (?1, ?2, ?3)",
            params![task_id, p.id, i as i64],
        )?;
    }
    Ok(())
}

/// Creates a task on `project`'s board (default column: "Pending"; default position: top of the column), with the
/// board's next number (D119) and who created it (D122).
pub fn create_task(store: &mut Store, project: Option<&str>, input: NewTask) -> Result<Task> {
    let personal = store.workspace_id().to_string();
    let author = store.author().map(str::to_string);
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        let title = valid_title(&input.title)?;
        let column = match input.column.as_deref().filter(|c| !c.trim().is_empty()) {
            Some(c) => columns::resolve(tx, &ws, c)?,
            None => columns::default_column(tx, &ws)?,
        };
        let type_id = match input.task_type.as_deref() {
            Some(t) => type_id(tx, &ws, t)?,
            None => None,
        };
        let start_date = dates::parse("Start date", input.start_date.as_deref().unwrap_or(""))?;
        let due_date = dates::parse("Due date", input.due_date.as_deref().unwrap_or(""))?;
        dates::check_order(start_date.as_deref(), due_date.as_deref())?;
        let priority = valid_priority(input.priority.as_deref().unwrap_or(""))?;
        let source_detail = valid_source_detail(&input.source_detail)?;
        let key = key_at(tx, &ws, &column.id, None, &input.position)?;
        let id = crate::new_id();
        let number = next_number(tx, &ws)?;
        let (created_by, created_by_person) = crate::projects::actor(tx, author.as_deref(), &ws)?;
        tx.execute(
            "INSERT INTO board_tasks
               (id, workspace_id, created_at, updated_at, column_id, title, type_id, source, description, sort_key,
                start_date, due_date, priority, number, source_detail, created_by, created_by_person)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                id,
                ws,
                now_ms(),
                column.id,
                title,
                type_id,
                input.source.trim(),
                input.description,
                key,
                start_date,
                due_date,
                priority,
                number,
                source_detail,
                created_by,
                created_by_person
            ],
        )?;
        set_assignees(tx, &ws, &id, &input.assignees)?;
        assign_developer(tx, &ws, &id)?;
        Ok((ws, id))
    })?;
    resolve(store.conn(), &ws, &id)
}

/// A developer's new task is assigned to its member person too: a developer only sees the tasks assigned to it
/// (`docs/sync-protocol.md` → Roles), and the server refuses others.
fn assign_developer(conn: &Connection, ws: &str, task_id: &str) -> Result<()> {
    let Some(me) = crate::projects::developer_person(conn, ws)? else {
        return Ok(());
    };
    let (assigned, count): (bool, i64) = conn.query_row(
        "SELECT coalesce(max(person_id = ?2), 0), count(*) FROM board_task_assignees WHERE task_id = ?1",
        params![task_id, me],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if assigned {
        return Ok(());
    }
    let here: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM people WHERE id = ?1 AND workspace_id = ?2)",
        params![me, ws],
        |r| r.get(0),
    )?;
    if !here {
        return Err(Error::Invalid(format!(
            "“{}” hasn't finished syncing on this computer yet, so the task can't be assigned to you. Try again in a \
             moment.",
            crate::projects::board_name(conn, ws)?
        )));
    }
    conn.execute(
        "INSERT INTO board_task_assignees (task_id, person_id, position) VALUES (?1, ?2, ?3)",
        params![task_id, me, count],
    )?;
    Ok(())
}

/// Changes the given fields of a task.
pub fn update_task(
    store: &mut Store,
    project: Option<&str>,
    task: &str,
    patch: TaskPatch,
) -> Result<Task> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        let t = resolve(tx, &ws, task)?;
        let title = match &patch.title {
            Some(title) => valid_title(title)?,
            None => t.title.clone(),
        };
        let type_id = match &patch.task_type {
            Some(key) => type_id(tx, &ws, key)?,
            None => t.type_id.clone(),
        };
        let source = patch
            .source
            .as_deref()
            .map(str::trim)
            .unwrap_or(&t.source)
            .to_string();
        let description = patch.description.clone().unwrap_or(t.description.clone());
        let source_detail = match &patch.source_detail {
            Some(v) => valid_source_detail(v)?,
            None => t.source_detail.clone(),
        };
        let start_date = match &patch.start_date {
            Some(v) => dates::parse("Start date", v)?,
            None => t.start_date.clone(),
        };
        let due_date = match &patch.due_date {
            Some(v) => dates::parse("Due date", v)?,
            None => t.due_date.clone(),
        };
        dates::check_order(start_date.as_deref(), due_date.as_deref())?;
        let priority = match &patch.priority {
            Some(p) => valid_priority(p)?,
            None => t.priority.clone(),
        };
        tx.execute(
            "UPDATE board_tasks SET title = ?2, type_id = ?3, source = ?4, description = ?5, updated_at = ?6,
                 start_date = ?7, due_date = ?8, priority = ?9, source_detail = ?10
             WHERE id = ?1",
            params![
                t.id,
                title,
                type_id,
                source,
                description,
                now_ms(),
                start_date,
                due_date,
                priority,
                source_detail
            ],
        )?;
        if let Some(names) = &patch.assignees {
            set_assignees(tx, &ws, &t.id, names)?;
        }
        Ok((ws, t.id))
    })?;
    resolve(store.conn(), &ws, &id)
}

/// Moves a task to `column` (id or name; `None` = its own column) at `position`. Only this task's row changes.
pub fn move_task(
    store: &mut Store,
    project: Option<&str>,
    task: &str,
    column: Option<&str>,
    position: Position,
) -> Result<Task> {
    let personal = store.workspace_id().to_string();
    let author = store.author().map(str::to_string);
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        let t = resolve(tx, &ws, task)?;
        if t.deleted {
            return Err(Error::Invalid(format!(
                "\"{}\" is in the trash. Restore it first.",
                t.title
            )));
        }
        let target = match column.filter(|c| !c.trim().is_empty()) {
            Some(c) => Some(columns::resolve(tx, &ws, c)?),
            None => None,
        };
        let column_id = target
            .as_ref()
            .map_or(t.column_id.as_str(), |c| c.id.as_str());
        let key = key_at(tx, &ws, column_id, Some(&t.id), &position)?;
        tx.execute(
            "UPDATE board_tasks SET column_id = ?2, sort_key = ?3, updated_at = ?4 WHERE id = ?1",
            params![t.id, column_id, key, now_ms()],
        )?;
        // Another column: the timeline records it (D94); a new place in the same column does not.
        if let Some(to) = target.filter(|c| c.id != t.column_id) {
            let by = crate::projects::actor(tx, author.as_deref(), &ws)?;
            super::updates::record_move(tx, &ws, &t.id, &t.column_name, &to.name, &by)?;
        }
        Ok((ws, t.id))
    })?;
    resolve(store.conn(), &ws, &id)
}

/// Moves a task to the trash.
pub fn delete_task(store: &mut Store, project: Option<&str>, task: &str) -> Result<Task> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "delete tasks")?;
        let t = resolve(tx, &ws, task)?;
        tx.execute(
            "UPDATE board_tasks SET deleted = 1, updated_at = ?2 WHERE id = ?1",
            params![t.id, now_ms()],
        )?;
        Ok((ws, t.id))
    })?;
    resolve(store.conn(), &ws, &id)
}

/// Takes a task out of the trash, back to the top of its column (or of the default column if its column
/// was deleted meanwhile).
pub fn restore_task(store: &mut Store, project: Option<&str>, task: &str) -> Result<Task> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        let t = resolve(tx, &ws, task)?;
        if !t.deleted {
            return Ok((ws, t.id));
        }
        let column_id = if columns::is_live(tx, &t.column_id)? {
            t.column_id.clone()
        } else {
            columns::default_column(tx, &ws)?.id
        };
        let key = key_at(tx, &ws, &column_id, Some(&t.id), &Position::Top)?;
        tx.execute(
            "UPDATE board_tasks SET deleted = 0, column_id = ?2, sort_key = ?3, updated_at = ?4 WHERE id = ?1",
            params![t.id, column_id, key, now_ms()],
        )?;
        Ok((ws, t.id))
    })?;
    resolve(store.conn(), &ws, &id)
}

/// Permanently deletes a task that is in the trash.
pub fn purge_task(store: &mut Store, project: Option<&str>, task: &str) -> Result<()> {
    let personal = store.workspace_id().to_string();
    store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "delete tasks")?;
        let t = resolve(tx, &ws, task)?;
        if !t.deleted {
            return Err(Error::Invalid(format!(
                "\"{}\" is not in the trash. Delete it first; only tasks in the trash can be deleted for good.",
                t.title
            )));
        }
        tx.execute("DELETE FROM board_tasks WHERE id = ?1", [&t.id])?;
        Ok(())
    })
}

/// Sync repair (`docs/sync-protocol.md` → Sync cycle, D29): live tasks whose column is deleted or missing move to
/// the bottom of the default column, keeping their order. Ordinary (stamped) writes. Returns how many moved; 0
/// when the board has no live column to move them to.
pub(crate) fn rehome_orphan_tasks(conn: &Connection, ws: &str) -> Result<usize> {
    let orphans: Vec<String> = {
        let mut stmt = conn.prepare_cached(
            "SELECT t.id FROM board_tasks t LEFT JOIN board_columns c ON c.id = t.column_id
             WHERE t.workspace_id = ?1 AND t.deleted = 0 AND (c.id IS NULL OR c.deleted = 1)
             ORDER BY t.column_id, t.sort_key, t.id",
        )?;
        let ids = stmt.query_map([ws], |r| r.get(0))?;
        ids.collect::<rusqlite::Result<_>>()?
    };
    if orphans.is_empty() {
        return Ok(0);
    }
    let Some(target) = super::default_column_id(conn, ws)? else {
        return Ok(0);
    };
    let now = now_ms();
    for id in &orphans {
        let key = key_at(conn, ws, &target, Some(id), &Position::Bottom)?;
        conn.execute(
            "UPDATE board_tasks SET column_id = ?2, sort_key = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, target, key, now],
        )?;
    }
    Ok(orphans.len())
}

/// Permanently deletes everything in `project`'s trash; returns how many tasks were removed.
pub fn empty_trash(store: &mut Store, project: Option<&str>) -> Result<usize> {
    let personal = store.workspace_id().to_string();
    store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "delete tasks")?;
        Ok(tx.execute(
            "DELETE FROM board_tasks WHERE workspace_id = ?1 AND deleted = 1",
            [&ws],
        )?)
    })
}

/// Moves a task to another board of this database (`target`: a project's id or name, the personal one included)
/// (`docs/sync-protocol.md` → Projects on the client): a new task with a new id at the top of the target's column of
/// the same name (else its default column), with the same title, source, description and creation time; the type of
/// the same name (created in the target with the same colour when missing); the assignees by name (unknown names
/// create people); the same start and due dates and priority; a copy of each live update (new id; same time, text and author); the
/// custom field values, each to the target's field of the same name and kind (created with its options when the target
/// has no field of that name; left out when its field there is of another kind or the target has no room for one more
/// field), select options matched by name (added when missing). The original goes to its board's trash, its updates
/// and values with it. One transaction. Returns the new task.
pub fn move_task_to_project(
    store: &mut Store,
    project: Option<&str>,
    task: &str,
    target: &str,
) -> Result<Task> {
    let personal = store.workspace_id().to_string();
    let (to, id) = store.write(|tx| {
        let from = scope(tx, &personal, project)?;
        let t = resolve(tx, &from, task)?;
        let to = scope(tx, &personal, Some(target))?;
        crate::projects::require_manager(tx, &from, "move tasks to another project")?;
        crate::projects::require_manager(tx, &to, "move tasks to another project")?;
        if to == from {
            return Err(Error::Invalid(format!(
                "\"{}\" is already in \"{}\". Name another project to move it to.",
                t.title,
                board_name(tx, &to)?
            )));
        }
        if t.deleted {
            return Err(Error::Invalid(format!(
                "\"{}\" is in the trash. Restore it first.",
                t.title
            )));
        }
        let k = name_key(&t.column_name);
        let column = match columns::list(tx, &to)?
            .into_iter()
            .find(|c| name_key(&c.name) == k)
        {
            Some(c) => c,
            None => columns::default_column(tx, &to)?,
        };
        let type_id = match (&t.type_name, &t.type_color) {
            (Some(name), color) => Some(match types::find_by_name(tx, &to, name)? {
                Some(ty) => ty.id,
                None => types::insert(tx, &to, name, color.as_deref().unwrap_or("yellow"))?,
            }),
            (None, _) => None,
        };
        let key = key_at(tx, &to, &column.id, None, &Position::Top)?;
        let id = crate::new_id();
        let now = now_ms();
        let number = next_number(tx, &to)?;
        // Its creator stays; on a project its person is the creator's member person there, if they are a member.
        let created_by_person = crate::projects::member_people(tx, &to)?
            .filter(|m| m.contains(&t.created_by_person))
            .map(|_| t.created_by_person.clone())
            .unwrap_or_default();
        tx.execute(
            "INSERT INTO board_tasks
               (id, workspace_id, created_at, updated_at, column_id, title, type_id, source, description, sort_key,
                start_date, due_date, priority, number, source_detail, created_by, created_by_person)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                id,
                to,
                t.created_at,
                now,
                column.id,
                t.title,
                type_id,
                t.source,
                t.description,
                key,
                t.start_date,
                t.due_date,
                t.priority,
                number,
                t.source_detail,
                t.created_by,
                created_by_person
            ],
        )?;
        let names: Vec<String> = t.assignees.iter().map(|p| p.name.clone()).collect();
        let people = carried_assignees(tx, &to, &names)?;
        write_assignees(tx, &id, &people)?;
        super::updates::copy_live(tx, &t.id, &to, &id)?;
        let values = fields::values_to_carry(tx, &t.id)?;
        fields::TargetFields::of(tx, &to)?.carry(tx, &id, &values)?;
        tx.execute(
            "UPDATE board_tasks SET deleted = 1, updated_at = ?2 WHERE id = ?1",
            params![t.id, now],
        )?;
        Ok((to, id))
    })?;
    resolve(store.conn(), &to, &id)
}
