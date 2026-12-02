use rusqlite::{params, Connection};

use super::TaskType;
use crate::text::{collapse_spaces, name_key};
use crate::{now_ms, sortkey, validate_color, Error, Result, Store};

pub(crate) fn list(conn: &Connection, ws: &str) -> Result<Vec<TaskType>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, color, sort_key FROM board_task_types
         WHERE workspace_id = ?1 AND deleted = 0 ORDER BY sort_key, id",
    )?;
    let rows = stmt.query_map([ws], |r| {
        Ok(TaskType {
            id: r.get(0)?,
            name: r.get(1)?,
            color: r.get(2)?,
            sort_key: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The editable list of task types (Bug, Feature, Task, Question by default).
pub fn list_types(store: &Store) -> Result<Vec<TaskType>> {
    list(store.conn(), store.workspace_id())
}

pub(crate) fn resolve(conn: &Connection, ws: &str, key: &str) -> Result<TaskType> {
    let all = list(conn, ws)?;
    let k = name_key(key);
    all.iter()
        .find(|t| t.id == key.trim())
        .or_else(|| all.iter().find(|t| name_key(&t.name) == k))
        .cloned()
        .ok_or_else(|| Error::not_found("type", key, all.iter().map(|t| t.name.clone()).collect()))
}

pub fn resolve_type(store: &Store, key: &str) -> Result<TaskType> {
    resolve(store.conn(), store.workspace_id(), key)
}

fn valid_name(conn: &Connection, ws: &str, name: &str, except: Option<&str>) -> Result<String> {
    let name = collapse_spaces(name);
    if name.is_empty() {
        return Err(Error::Invalid("A type needs a name.".into()));
    }
    if name.chars().count() > 40 {
        return Err(Error::Invalid(
            "Type names can be at most 40 characters.".into(),
        ));
    }
    let k = name_key(&name);
    if list(conn, ws)?
        .iter()
        .any(|t| Some(t.id.as_str()) != except && name_key(&t.name) == k)
    {
        return Err(Error::Invalid(format!(
            "There is already a type called \"{name}\"."
        )));
    }
    Ok(name)
}

/// Adds a type at the end of the list.
pub fn create_type(store: &mut Store, name: &str, color: Option<&str>) -> Result<TaskType> {
    let ws = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let name = valid_name(tx, &ws, name, None)?;
        let color = validate_color(color.unwrap_or("yellow"))?;
        let last = list(tx, &ws)?.last().map(|t| t.sort_key.clone());
        let key = sortkey::between(last.as_deref(), None)?;
        let id = crate::new_id();
        tx.execute(
            "INSERT INTO board_task_types (id, workspace_id, created_at, updated_at, name, color, sort_key)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6)",
            params![id, ws, now_ms(), name, color, key],
        )?;
        Ok(id)
    })?;
    resolve_type(store, &id)
}

/// Renames and/or recolours a type.
pub fn update_type(
    store: &mut Store,
    task_type: &str,
    name: Option<&str>,
    color: Option<&str>,
) -> Result<TaskType> {
    let ws = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let t = resolve(tx, &ws, task_type)?;
        let name = match name {
            Some(n) => valid_name(tx, &ws, n, Some(&t.id))?,
            None => t.name.clone(),
        };
        let color = match color {
            Some(c) => validate_color(c)?,
            None => t.color.clone(),
        };
        tx.execute(
            "UPDATE board_task_types SET name = ?2, color = ?3, updated_at = ?4 WHERE id = ?1",
            params![t.id, name, color, now_ms()],
        )?;
        Ok(t.id)
    })?;
    resolve_type(store, &id)
}

/// Deletes a type; tasks of that type are left without a type. Returns how many tasks were affected.
pub fn delete_type(store: &mut Store, task_type: &str) -> Result<usize> {
    let ws = store.workspace_id().to_string();
    store.write(|tx| {
        let t = resolve(tx, &ws, task_type)?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE board_tasks SET type_id = NULL, updated_at = ?2 WHERE type_id = ?1",
            params![t.id, now],
        )?;
        tx.execute(
            "UPDATE board_task_types SET deleted = 1, updated_at = ?2 WHERE id = ?1",
            params![t.id, now],
        )?;
        Ok(n)
    })
}
