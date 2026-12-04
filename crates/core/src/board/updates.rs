//! A task's updates: its timeline of entries (when it happened, and what), newest first. Each update is its own
//! synced record (`board_task_updates`), so two people adding updates to one task at once both keep theirs. Besides the
//! updates people write, the timeline holds the task's column changes, recorded by [`record_move`] (D94).

use rusqlite::{params, Connection, OptionalExtension};

use super::{tasks, NewTaskUpdate, TaskUpdate, TaskUpdatePatch, UPDATE_KIND_MOVE};
use crate::projects::{board_name, scope};
use crate::{now_ms, Error, Result, Store};

/// Longest update text, in characters.
pub const MAX_UPDATE_TEXT: usize = 10_000;

/// Earliest `at`: 1970-01-01T00:00:00Z.
const MIN_AT: i64 = 0;
/// Latest `at`: 9999-12-31T23:59:59.999Z.
const MAX_AT: i64 = 253_402_300_799_999;

const SELECT: &str =
    "SELECT id, task_id, at, text, author, created_at, updated_at, deleted, workspace_id, kind, from_column,
            to_column, author_person
     FROM board_task_updates";

/// An update with its soft-delete flag and workspace.
struct Row {
    update: TaskUpdate,
    deleted: bool,
    workspace_id: String,
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        update: TaskUpdate {
            id: r.get(0)?,
            task_id: r.get(1)?,
            at: r.get(2)?,
            text: r.get(3)?,
            author: r.get(4)?,
            created_at: r.get(5)?,
            updated_at: r.get(6)?,
            kind: r.get(9)?,
            from_column: r.get(10)?,
            to_column: r.get(11)?,
            author_person: r.get(12)?,
        },
        deleted: r.get::<_, i64>(7)? != 0,
        workspace_id: r.get(8)?,
    })
}

fn valid_text(text: &str) -> Result<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::Invalid(
            "An update needs some text: what happened?".into(),
        ));
    }
    let n = text.chars().count();
    if n > MAX_UPDATE_TEXT {
        return Err(Error::Invalid(format!(
            "An update can be at most {MAX_UPDATE_TEXT} characters (this one has {n}); split it into several \
             updates or put the details in the task's description."
        )));
    }
    Ok(text.to_string())
}

fn valid_at(at: i64) -> Result<i64> {
    if !(MIN_AT..=MAX_AT).contains(&at) {
        return Err(Error::Invalid(format!(
            "The time of an update ({at}) must be between 1970-01-01 and 9999-12-31: milliseconds since the Unix \
             epoch, UTC (e.g. 1773446400000 for 2026-03-14)."
        )));
    }
    Ok(at)
}

/// An update of the board `ws` by id (deleted ones included). The id of an update on another board is an error that
/// names that board.
fn resolve(conn: &Connection, ws: &str, id: &str) -> Result<Row> {
    let id = id.trim();
    let found = conn
        .prepare_cached(&format!("{SELECT} WHERE id = ?1"))?
        .query_row([id], row)
        .optional()?;
    let Some(found) = found else {
        return Err(Error::not_found("update", id, Vec::new()));
    };
    if found.workspace_id != ws {
        return Err(Error::Invalid(format!(
            "That update is in the project \"{}\", not in \"{}\". Name that project to work on it.",
            board_name(conn, &found.workspace_id)?,
            board_name(conn, ws)?
        )));
    }
    Ok(found)
}

fn load(conn: &Connection, id: &str) -> Result<TaskUpdate> {
    Ok(conn
        .prepare_cached(&format!("{SELECT} WHERE id = ?1"))?
        .query_row([id], row)?
        .update)
}

/// The live updates of a task (trashed tasks included), newest first: by `at`, then by creation, then by id.
pub fn list_task_updates(
    store: &Store,
    project: Option<&str>,
    task: &str,
) -> Result<Vec<TaskUpdate>> {
    let conn = store.conn();
    let ws = scope(conn, store.workspace_id(), project)?;
    let t = tasks::resolve(conn, &ws, task)?;
    live_updates(conn, &t.id)
}

/// The live updates of a task, newest first.
pub(crate) fn live_updates(conn: &Connection, task_id: &str) -> Result<Vec<TaskUpdate>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE task_id = ?1 AND deleted = 0 ORDER BY at DESC, created_at DESC, id DESC"
    ))?;
    let rows = stmt.query_map([task_id], row)?;
    Ok(rows
        .map(|r| r.map(|r| r.update))
        .collect::<rusqlite::Result<_>>()?)
}

/// Inserts an update row (stamped by the triggers) by `author` (name, person id on the board; D106). Returns its id.
fn insert(
    conn: &Connection,
    ws: &str,
    task_id: &str,
    at: i64,
    text: &str,
    author: &(String, String),
) -> Result<String> {
    let id = crate::new_id();
    conn.execute(
        "INSERT INTO board_task_updates (id, workspace_id, task_id, at, text, author, author_person, created_at,
                                         updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![id, ws, task_id, at, text, author.0, author.1, now_ms()],
    )?;
    Ok(id)
}

/// Copies the live updates of task `from` to task `to` of the board `ws`, each with a new id and the same time, text,
/// author, creation time and kind (moving a task to another project). Returns how many it copied.
pub(crate) fn copy_live(conn: &Connection, from: &str, ws: &str, to: &str) -> Result<usize> {
    let now = now_ms();
    let updates = live_updates(conn, from)?;
    for u in &updates {
        conn.execute(
            "INSERT INTO board_task_updates (id, workspace_id, task_id, at, text, author, created_at, updated_at,
                                             kind, from_column, to_column, author_person)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                crate::new_id(),
                ws,
                to,
                u.at,
                u.text,
                u.author,
                u.created_at,
                now,
                u.kind,
                u.from_column,
                u.to_column,
                // A member's person is the same on the new board only if it is a member there too.
                person_on(conn, ws, &u.author_person)?
            ],
        )?;
    }
    Ok(updates.len())
}

/// `person` when it is a person of the board `ws` that tasks there can name (a member's person on a project), else
/// `""`.
fn person_on(conn: &Connection, ws: &str, person: &str) -> Result<String> {
    if person.is_empty() {
        return Ok(String::new());
    }
    Ok(match crate::projects::member_people(conn, ws)? {
        Some(members) if members.iter().any(|m| m == person) => person.to_string(),
        _ => String::new(),
    })
}

/// Records on the timeline of the task `task_id` (board `ws`) that `author` (name, person id; D106) moved it from the
/// column named `from` to the one named `to` (D94). Its text says so in English, for the versions that show it as a
/// plain update.
pub(crate) fn record_move(
    conn: &Connection,
    ws: &str,
    task_id: &str,
    from: &str,
    to: &str,
    author: &(String, String),
) -> Result<()> {
    let now = now_ms();
    conn.execute(
        "INSERT INTO board_task_updates (id, workspace_id, task_id, at, text, author, author_person, created_at,
                                         updated_at, kind, from_column, to_column)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?4, ?4, ?8, ?9, ?10)",
        params![
            crate::new_id(),
            ws,
            task_id,
            now,
            format!("Moved from \u{201c}{from}\u{201d} to \u{201c}{to}\u{201d}."),
            author.0,
            author.1,
            UPDATE_KIND_MOVE,
            from,
            to
        ],
    )?;
    Ok(())
}

/// A column change is the app's record, not someone's update: it is not edited or deleted on its own.
fn check_written(u: &Row) -> Result<()> {
    if u.update.kind == UPDATE_KIND_MOVE {
        return Err(Error::Invalid(format!(
            "That entry records a column change (from \"{}\" to \"{}\"); the app keeps those as they are. Add an \
             update to say more.",
            u.update.from_column, u.update.to_column
        )));
    }
    Ok(())
}

/// Adds an update to a task of `project` (`at` defaults to now). Not on a task in the trash.
pub fn add_task_update(
    store: &mut Store,
    project: Option<&str>,
    task: &str,
    input: NewTaskUpdate,
) -> Result<TaskUpdate> {
    let personal = store.workspace_id().to_string();
    let author = store.author().map(str::to_string);
    let id = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        let t = tasks::resolve(tx, &ws, task)?;
        if t.deleted {
            return Err(Error::Invalid(format!(
                "\"{}\" is in the trash. Restore it first to add an update.",
                t.title
            )));
        }
        let text = valid_text(&input.text)?;
        let at = valid_at(input.at.unwrap_or_else(now_ms))?;
        // Who writes it (D106): the store's author or the signed-in person; the given name on the local profile.
        let mut by = crate::projects::actor(tx, author.as_deref(), &ws)?;
        if by.0.is_empty() {
            by.0 = crate::text::collapse_spaces(&input.author);
        }
        insert(tx, &ws, &t.id, at, &text, &by)
    })?;
    load(store.conn(), &id)
}

/// Changes the time and/or text of an update of `project`.
pub fn update_task_update(
    store: &mut Store,
    project: Option<&str>,
    update: &str,
    patch: TaskUpdatePatch,
) -> Result<TaskUpdate> {
    let personal = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        let u = resolve(tx, &ws, update)?;
        check_written(&u)?;
        if u.deleted {
            return Err(Error::Invalid(
                "That update was deleted. Restore it first to change it.".into(),
            ));
        }
        let text = match &patch.text {
            Some(text) => valid_text(text)?,
            None => u.update.text.clone(),
        };
        let at = match patch.at {
            Some(at) => valid_at(at)?,
            None => u.update.at,
        };
        if text != u.update.text || at != u.update.at {
            tx.execute(
                "UPDATE board_task_updates SET text = ?2, at = ?3, updated_at = ?4 WHERE id = ?1",
                params![u.update.id, text, at, now_ms()],
            )?;
        }
        Ok(u.update.id)
    })?;
    load(store.conn(), &id)
}

/// Deletes an update of `project` (kept as deleted, so it can be restored: Undo). Returns it.
pub fn delete_task_update(
    store: &mut Store,
    project: Option<&str>,
    update: &str,
) -> Result<TaskUpdate> {
    set_deleted(store, project, update, true)
}

/// Brings back a deleted update of `project`. Returns it.
pub fn restore_task_update(
    store: &mut Store,
    project: Option<&str>,
    update: &str,
) -> Result<TaskUpdate> {
    set_deleted(store, project, update, false)
}

fn set_deleted(
    store: &mut Store,
    project: Option<&str>,
    update: &str,
    deleted: bool,
) -> Result<TaskUpdate> {
    let personal = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        let u = resolve(tx, &ws, update)?;
        check_written(&u)?;
        if u.deleted != deleted {
            tx.execute(
                "UPDATE board_task_updates SET deleted = ?2, updated_at = ?3 WHERE id = ?1",
                params![u.update.id, deleted, now_ms()],
            )?;
        }
        Ok(u.update.id)
    })?;
    load(store.conn(), &id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_time_are_checked() {
        assert_eq!(valid_text("  Kick-off \n").unwrap(), "Kick-off");
        assert!(valid_text(" \n ")
            .unwrap_err()
            .to_string()
            .contains("needs some text"));
        valid_text(&"é".repeat(MAX_UPDATE_TEXT)).unwrap();
        let e = valid_text(&"é".repeat(MAX_UPDATE_TEXT + 1))
            .unwrap_err()
            .to_string();
        assert!(e.contains("10000") && e.contains("10001"), "{e}");
        valid_at(0).unwrap();
        valid_at(MAX_AT).unwrap();
        for bad in [-1, MAX_AT + 1, i64::MIN, i64::MAX] {
            let e = valid_at(bad).unwrap_err().to_string();
            assert!(e.contains("1970-01-01") && e.contains("9999-12-31"), "{e}");
        }
    }
}
