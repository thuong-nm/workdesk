use rusqlite::{params, Connection, OptionalExtension};

use super::{key_for_position, Column, Position};
use crate::projects::scope;
use crate::text::{collapse_spaces, name_key};
use crate::{now_ms, sortkey, validate_color, Error, Result, Store};

const SELECT: &str = "SELECT c.id, c.name, c.color, c.sort_key, c.created_at, c.updated_at,
        (SELECT COUNT(*) FROM board_tasks t WHERE t.column_id = c.id AND t.deleted = 0), c.done
     FROM board_columns c";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Column> {
    Ok(Column {
        id: r.get(0)?,
        name: r.get(1)?,
        color: r.get(2)?,
        sort_key: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
        task_count: r.get(6)?,
        done: r.get::<_, i64>(7)? != 0,
    })
}

pub(crate) fn list(conn: &Connection, ws: &str) -> Result<Vec<Column>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE c.workspace_id = ?1 AND c.deleted = 0 ORDER BY c.sort_key, c.id"
    ))?;
    let rows = stmt.query_map([ws], row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Columns of `project`'s board (`None` = the current project) in board order, with their task counts.
pub fn list_columns(store: &Store, project: Option<&str>) -> Result<Vec<Column>> {
    let ws = scope(store.conn(), store.workspace_id(), project)?;
    list(store.conn(), &ws)
}

/// Finds a live column by id or (case-insensitive) name.
pub(crate) fn resolve(conn: &Connection, ws: &str, key: &str) -> Result<Column> {
    let all = list(conn, ws)?;
    let k = name_key(key);
    all.iter()
        .find(|c| c.id == key.trim())
        .or_else(|| all.iter().find(|c| name_key(&c.name) == k))
        .cloned()
        .ok_or_else(|| {
            Error::not_found("column", key, all.iter().map(|c| c.name.clone()).collect())
        })
}

pub fn resolve_column(store: &Store, project: Option<&str>, key: &str) -> Result<Column> {
    let ws = scope(store.conn(), store.workspace_id(), project)?;
    resolve(store.conn(), &ws, key)
}

pub fn get_column(store: &Store, project: Option<&str>, id: &str) -> Result<Column> {
    resolve_column(store, project, id)
}

fn valid_name(conn: &Connection, ws: &str, name: &str, except: Option<&str>) -> Result<String> {
    let name = collapse_spaces(name);
    if name.is_empty() {
        return Err(Error::Invalid("A column needs a name.".into()));
    }
    if name.chars().count() > 60 {
        return Err(Error::Invalid(
            "Column names can be at most 60 characters.".into(),
        ));
    }
    let k = name_key(&name);
    if list(conn, ws)?
        .iter()
        .any(|c| Some(c.id.as_str()) != except && name_key(&c.name) == k)
    {
        return Err(Error::Invalid(format!(
            "There is already a column called \"{name}\"."
        )));
    }
    Ok(name)
}

/// Sort keys of the live columns except `skip`, in order.
fn ordered_keys(conn: &Connection, ws: &str, skip: Option<&str>) -> Result<Vec<(String, String)>> {
    Ok(list(conn, ws)?
        .into_iter()
        .filter(|c| Some(c.id.as_str()) != skip)
        .map(|c| (c.id, c.sort_key))
        .collect())
}

/// A sort key for `position`, re-spreading the other columns first if keys got too long.
fn key_at(conn: &Connection, ws: &str, skip: Option<&str>, position: &Position) -> Result<String> {
    let ordered = ordered_keys(conn, ws, skip)?;
    if let Some(k) = key_for_position(&ordered, position, "column")? {
        return Ok(k);
    }
    for ((id, _), key) in ordered.iter().zip(sortkey::spread(ordered.len())) {
        conn.execute(
            "UPDATE board_columns SET sort_key = ?2 WHERE id = ?1",
            params![id, key],
        )?;
    }
    let ordered = ordered_keys(conn, ws, skip)?;
    key_for_position(&ordered, position, "column")?
        .ok_or_else(|| Error::Invalid("could not compute a column position".into()))
}

/// Adds a column (default: at the right end).
pub fn create_column(
    store: &mut Store,
    project: Option<&str>,
    name: &str,
    color: Option<&str>,
    position: Option<Position>,
) -> Result<Column> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its columns")?;
        let name = valid_name(tx, &ws, name, None)?;
        let color = validate_color(color.unwrap_or("pencil"))?;
        let key = key_at(tx, &ws, None, &position.unwrap_or(Position::Bottom))?;
        let id = crate::new_id();
        tx.execute(
            "INSERT INTO board_columns (id, workspace_id, created_at, updated_at, name, color, sort_key)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6)",
            params![id, ws, now_ms(), name, color, key],
        )?;
        Ok((ws, id))
    })?;
    resolve(store.conn(), &ws, &id)
}

pub fn rename_column(
    store: &mut Store,
    project: Option<&str>,
    column: &str,
    new_name: &str,
) -> Result<Column> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its columns")?;
        let c = resolve(tx, &ws, column)?;
        let name = valid_name(tx, &ws, new_name, Some(&c.id))?;
        tx.execute(
            "UPDATE board_columns SET name = ?2, updated_at = ?3 WHERE id = ?1",
            params![c.id, name, now_ms()],
        )?;
        Ok((ws, c.id))
    })?;
    resolve(store.conn(), &ws, &id)
}

pub fn set_column_color(
    store: &mut Store,
    project: Option<&str>,
    column: &str,
    color: &str,
) -> Result<Column> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its columns")?;
        let c = resolve(tx, &ws, column)?;
        let color = validate_color(color)?;
        tx.execute(
            "UPDATE board_columns SET color = ?2, updated_at = ?3 WHERE id = ?1",
            params![c.id, color, now_ms()],
        )?;
        Ok((ws, c.id))
    })?;
    resolve(store.conn(), &ws, &id)
}

/// Marks a column as the place of finished tasks (`done`), or not: its tasks then get no due-date reminders. Any number
/// of columns may be done. Synced like any change of the column; writes nothing when the flag is already so.
pub fn set_column_done(
    store: &mut Store,
    project: Option<&str>,
    column: &str,
    done: bool,
) -> Result<Column> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its columns")?;
        let c = resolve(tx, &ws, column)?;
        if c.done != done {
            tx.execute(
                "UPDATE board_columns SET done = ?2, updated_at = ?3 WHERE id = ?1",
                params![c.id, done, now_ms()],
            )?;
        }
        Ok((ws, c.id))
    })?;
    resolve(store.conn(), &ws, &id)
}

/// Moves a column (rewrites only its own sort key).
pub fn move_column(
    store: &mut Store,
    project: Option<&str>,
    column: &str,
    position: Position,
) -> Result<Column> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its columns")?;
        let c = resolve(tx, &ws, column)?;
        let key = key_at(tx, &ws, Some(&c.id), &position)?;
        tx.execute(
            "UPDATE board_columns SET sort_key = ?2, updated_at = ?3 WHERE id = ?1",
            params![c.id, key, now_ms()],
        )?;
        Ok((ws, c.id))
    })?;
    resolve(store.conn(), &ws, &id)
}

/// Deletes a column (soft). A column that still has tasks needs `move_tasks_to`; its tasks (and the trashed
/// ones that belonged to it) go to the bottom of that column. The last column can't be deleted.
pub fn delete_column(
    store: &mut Store,
    project: Option<&str>,
    column: &str,
    move_tasks_to: Option<&str>,
) -> Result<()> {
    let personal = store.workspace_id().to_string();
    store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its columns")?;
        let c = resolve(tx, &ws, column)?;
        let all = list(tx, &ws)?;
        if all.len() <= 1 {
            return Err(Error::Invalid(
                "The board needs at least one column, so the last one can't be deleted.".into(),
            ));
        }
        let others: Vec<String> = all
            .iter()
            .filter(|o| o.id != c.id)
            .map(|o| o.name.clone())
            .collect();
        let target = match move_tasks_to.map(str::trim).filter(|s| !s.is_empty()) {
            Some(t) => {
                let t = resolve(tx, &ws, t)?;
                if t.id == c.id {
                    return Err(Error::Invalid(format!(
                        "Tasks can't move to \"{}\": that is the column being deleted. Pick another one: {}.",
                        c.name,
                        others.join(", ")
                    )));
                }
                Some(t)
            }
            None => None,
        };
        if c.task_count > 0 && target.is_none() {
            return Err(Error::ColumnNotEmpty {
                column: c.name.clone(),
                count: c.task_count as usize,
                others,
            });
        }
        let now = now_ms();
        if let Some(t) = target {
            let moving: Vec<String> = {
                let mut stmt = tx.prepare(
                    "SELECT id FROM board_tasks WHERE column_id = ?1 ORDER BY deleted, sort_key, id",
                )?;
                let ids = stmt.query_map([&c.id], |r| r.get(0))?;
                ids.collect::<rusqlite::Result<_>>()?
            };
            for id in moving {
                let key = super::tasks::key_at(tx, &ws, &t.id, None, &Position::Bottom)?;
                tx.execute(
                    "UPDATE board_tasks SET column_id = ?2, sort_key = ?3, updated_at = ?4 WHERE id = ?1",
                    params![id, t.id, key, now],
                )?;
            }
        }
        tx.execute(
            "UPDATE board_columns SET deleted = 1, updated_at = ?2 WHERE id = ?1",
            params![c.id, now],
        )?;
        Ok(())
    })
}

/// Sync repair (`docs/sync-protocol.md` → Sync cycle): two devices can delete the last columns between them (each
/// keeps one, the merge keeps none). Then the column deleted last (greatest HLC, the same on every device) is
/// restored, so the board keeps a column and tasks have somewhere to be. An ordinary (stamped) write. Returns whether
/// it restored one.
pub(crate) fn restore_one_if_none_left(conn: &Connection, ws: &str) -> Result<bool> {
    if !list(conn, ws)?.is_empty() {
        return Ok(false);
    }
    let last: Option<String> = conn
        .query_row(
            "SELECT id FROM board_columns WHERE workspace_id = ?1 AND deleted = 1
             ORDER BY hlc DESC, id DESC LIMIT 1",
            [ws],
            |r| r.get(0),
        )
        .optional()?;
    let Some(id) = last else {
        return Ok(false);
    };
    conn.execute(
        "UPDATE board_columns SET deleted = 0, updated_at = ?2 WHERE id = ?1",
        params![id, now_ms()],
    )?;
    tracing::info!(column = %id, "no column was left after sync; restored the last one deleted");
    Ok(true)
}

/// The column new tasks go to: "Pending" if it exists, else the first one.
pub(crate) fn default_column(conn: &Connection, ws: &str) -> Result<Column> {
    let all = list(conn, ws)?;
    let k = name_key(super::DEFAULT_COLUMN_NAME);
    all.iter()
        .find(|c| name_key(&c.name) == k)
        .or_else(|| all.first())
        .cloned()
        .ok_or_else(|| Error::Invalid("The board has no columns. Create one first.".into()))
}

/// Whether the column exists and is live.
pub(crate) fn is_live(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM board_columns WHERE id = ?1 AND deleted = 0",
            [id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}
