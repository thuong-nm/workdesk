//! The local (blocking) steps of a sync cycle (`docs/sync-protocol.md` → Sync cycle): collect and encode local
//! changes, apply push results, stage pulled pages in `sync_inbox`, apply the inbox in dependency order (merged per
//! field: [`super::fields::merge_records`]), repair every board, and seed a new account.
//!
//! Every function runs on the sync engine's own connection.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{Map, Value};

use super::codec::{self, EntitySpec, ASSIGNEES};
use super::fields::{merge_records, DELETED, UNSET_STAMP};
use super::hlc::{clock, Hlc};
use super::state;
use super::wire::{PullResponse, PushResponse, SyncRecord};
use super::{entity_rank, SYNCED_TABLES};
use crate::{Error, Result, Store};

/// `GLOB` pattern of a well-formed HLC (15 digits, `-`, 5 digits).
const HLC_GLOB: &str =
    "[0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]-[0-9][0-9][0-9][0-9][0-9]";

/// A dirty row or a pending purge, as collected at the start of a push.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DirtyKey {
    pub entity: &'static str,
    pub id: String,
    pub hlc: String,
    pub purge: bool,
}

/// What applying the inbox did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ApplyStats {
    /// Remote versions written (inserts, merges, soft deletes).
    pub applied: usize,
    /// Rows deleted for good because of a remote purge.
    pub purged: usize,
    /// Versions this row already holds (our own coming back, or an equal one): the row is marked clean.
    pub clean: usize,
    /// Remote versions that change nothing here (older on every field).
    pub ignored: usize,
    /// Left in the inbox because a column or type they reference is missing.
    pub parked: usize,
    /// Dropped: unknown entity, malformed record, a workspace this database does not hold, an id of another workspace.
    pub skipped: usize,
    /// Assignee ids skipped because the person is unknown here.
    pub unknown_assignees: usize,
    /// The tasks and notes whose purge record was applied or ignored.
    pub purged_ids: PurgedIds,
}

/// Ids of the tasks, notes, task updates, custom fields, their values, drawings and drawing elements whose purge record
/// (`data: null`) the apply step applied or ignored. A
/// purge of a row that doesn't exist here leaves no trace in the database, so this is what keeps the copy of the local
/// profile, which runs right after the first complete pull, from bringing such a row back (`docs/sync-protocol.md` →
/// Copying local data into an account).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PurgedIds {
    pub tasks: HashSet<String>,
    pub notes: HashSet<String>,
    pub updates: HashSet<String>,
    pub fields: HashSet<String>,
    pub values: HashSet<String>,
    pub drawings: HashSet<String>,
    pub elements: HashSet<String>,
}

impl PurgedIds {
    /// The set of `entity` (`None` for entities the copy doesn't need).
    fn set_mut(&mut self, entity: &str) -> Option<&mut HashSet<String>> {
        match entity {
            "board_tasks" => Some(&mut self.tasks),
            "notes" => Some(&mut self.notes),
            "board_task_updates" => Some(&mut self.updates),
            "board_fields" => Some(&mut self.fields),
            "board_field_values" => Some(&mut self.values),
            "drawings" => Some(&mut self.drawings),
            "drawing_elements" => Some(&mut self.elements),
            _ => None,
        }
    }
}

/// What applying a push response did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PushStats {
    pub accepted: usize,
    /// Server results staged in the inbox (merged per field by the next apply).
    pub merged: usize,
    /// Rows replaced by the server's version as it is.
    pub rejected: usize,
    /// Records of a workspace the account may not write (nothing changed here).
    pub refused: usize,
}

/// The entities that belong to the personal workspace only: a record of them in a project is dropped.
const PERSONAL_ONLY: [&str; 3] = ["notes", "drawings", "drawing_elements"];

fn static_table(entity: &str) -> Option<&'static str> {
    SYNCED_TABLES.iter().copied().find(|t| *t == entity)
}

/// The column that holds a table's workspace (a `workspaces` row is its own workspace).
fn workspace_column(table: &str) -> &'static str {
    if table == "workspaces" {
        "id"
    } else {
        "workspace_id"
    }
}

/// Gives rows (and pending purges) whose `hlc` is not a valid HLC a fresh one, so they can be pushed and ordered;
/// their `field_hlcs` becomes `''` (every field at the new stamp). Rows that were never stamped are marked dirty. The
/// caller holds stamping suppression.
pub(crate) fn restamp_invalid(conn: &Connection, device_id: &str) -> Result<usize> {
    let mut n = 0;
    for table in SYNCED_TABLES {
        let ids: Vec<String> = {
            let mut stmt = conn.prepare(&format!(
                "SELECT id FROM {table} WHERE hlc NOT GLOB '{HLC_GLOB}'"
            ))?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in ids {
            n += conn.execute(
                &format!(
                    "UPDATE {table} SET hlc = ?2, dirty = 1, device_id = ?3, field_hlcs = '' WHERE id = ?1"
                ),
                params![id, clock().tick().to_string(), device_id],
            )?;
        }
        conn.execute(
            &format!("UPDATE {table} SET device_id = ?1 WHERE dirty = 1 AND device_id = ''"),
            [device_id],
        )?;
    }
    let purges: Vec<(String, String)> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT entity, id FROM sync_purged WHERE hlc NOT GLOB '{HLC_GLOB}'"
        ))?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (entity, id) in purges {
        n += conn.execute(
            "UPDATE sync_purged SET hlc = ?3 WHERE entity = ?1 AND id = ?2",
            params![entity, id, clock().tick().to_string()],
        )?;
    }
    conn.execute(
        "UPDATE sync_purged SET device_id = ?1 WHERE device_id = ''",
        [device_id],
    )?;
    Ok(n)
}

/// Dirty rows and pending purges of the workspaces in `workspaces` (the personal one and every registered project;
/// rows of an unregistered project wait), oldest change first. Purges of unknown entities are dropped.
pub(crate) fn dirty_keys(conn: &Connection, workspaces: &HashSet<String>) -> Result<Vec<DirtyKey>> {
    let mut keys = Vec::new();
    for table in SYNCED_TABLES {
        let mut stmt = conn.prepare(&format!(
            "SELECT id, hlc, {} FROM {table} WHERE dirty = 1",
            workspace_column(table)
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (id, hlc, ws) = row?;
            if workspaces.contains(&ws) {
                keys.push(DirtyKey {
                    entity: table,
                    id,
                    hlc,
                    purge: false,
                });
            }
        }
    }
    let purges: Vec<(String, String, String, String)> = {
        let mut stmt = conn.prepare("SELECT entity, id, hlc, workspace_id FROM sync_purged")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (entity, id, hlc, ws) in purges {
        match static_table(&entity) {
            Some(table) => {
                if workspaces.contains(&ws) {
                    keys.push(DirtyKey {
                        entity: table,
                        id,
                        hlc,
                        purge: true,
                    });
                }
            }
            None => {
                tracing::warn!(%entity, "dropping a pending purge of an unknown entity");
                conn.execute(
                    "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2",
                    params![entity, id],
                )?;
            }
        }
    }
    keys.sort_by(|a, b| {
        (a.hlc.as_str(), entity_rank(a.entity), a.id.as_str()).cmp(&(
            b.hlc.as_str(),
            entity_rank(b.entity),
            b.id.as_str(),
        ))
    });
    Ok(keys)
}

/// Encodes the current state of `keys` (records with `data` carry complete `fields`). Rows that are no longer dirty
/// or no longer exist are left out.
pub(crate) fn encode_keys(
    conn: &Connection,
    keys: &[DirtyKey],
    device_id: &str,
) -> Result<Vec<SyncRecord>> {
    let mut out = Vec::with_capacity(keys.len());
    for k in keys {
        if k.purge {
            let row: Option<(String, String, i64, String)> = conn
                .prepare_cached(
                    "SELECT workspace_id, hlc, version, device_id FROM sync_purged
                     WHERE entity = ?1 AND id = ?2",
                )?
                .query_row(params![k.entity, k.id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .optional()?;
            if let Some((workspace_id, hlc, version, device)) = row {
                out.push(SyncRecord {
                    entity: k.entity.to_string(),
                    id: k.id.clone(),
                    workspace_id,
                    data: None,
                    fields: None,
                    version,
                    hlc,
                    deleted: true,
                    device_id: if device.is_empty() {
                        device_id.to_string()
                    } else {
                        device
                    },
                    server_seq: None,
                    updated_at: None,
                    hidden: false,
                });
            }
        } else if let Some(spec) = codec::spec(k.entity) {
            if let Some((rec, true)) = codec::encode(conn, spec, &k.id)? {
                out.push(rec);
            }
        }
    }
    Ok(out)
}

/// Applies a push response (`docs/sync-protocol.md` → Sync cycle, step 2). The caller holds stamping suppression.
///
/// - accepted: the row is marked clean when its `hlc` is still the pushed one (edits made meanwhile stay dirty); an
///   accepted purge is forgotten;
/// - merged: the server's result is staged in the inbox, so the apply step merges it like a pulled record;
/// - rejected: the row is replaced by the server's version as it is (values, stamps, `dirty = 0`);
/// - refused: the engine refreshes the projects; a row a developer may not write (`forbidden`, `not_visible`) goes
///   ([`drop_refused`]), others stay as they are.
pub(crate) fn apply_push_result(
    conn: &Connection,
    pushed: &[SyncRecord],
    resp: &PushResponse,
) -> Result<PushStats> {
    let by_key: HashMap<(&str, &str), &SyncRecord> = pushed
        .iter()
        .map(|r| ((r.entity.as_str(), r.id.as_str()), r))
        .collect();
    let mut stats = PushStats::default();
    for a in &resp.accepted {
        let Some(rec) = by_key.get(&(a.entity.as_str(), a.id.as_str())) else {
            continue;
        };
        let Some(table) = static_table(&rec.entity) else {
            continue;
        };
        if rec.is_purge() {
            conn.execute(
                "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2 AND hlc = ?3",
                params![table, rec.id, rec.hlc],
            )?;
        } else {
            conn.execute(
                &format!("UPDATE {table} SET dirty = 0 WHERE id = ?1 AND hlc = ?2"),
                params![rec.id, rec.hlc],
            )?;
        }
        stats.accepted += 1;
    }
    for m in &resp.merged {
        stage(conn, &m.server_record)?;
        stats.merged += 1;
    }
    for r in &resp.rejected {
        replace_with(conn, &r.server_record)?;
        stats.rejected += 1;
    }
    for r in &resp.refused {
        tracing::info!(entity = %r.entity, id = %r.id, workspace = %r.workspace_id, reason = %r.reason,
            "the server refused a pushed record");
        if matches!(r.reason.as_str(), REFUSED_FORBIDDEN | REFUSED_NOT_VISIBLE) {
            drop_refused(conn, &r.entity, &r.id, &r.workspace_id)?;
        }
        stats.refused += 1;
    }
    Ok(stats)
}

/// `refused` reason (protocol 4): a developer may not write the record and the server has no version of it.
pub(crate) const REFUSED_FORBIDDEN: &str = "forbidden";
/// `refused` reason (protocol 4): the record belongs to a task the developer can't see.
pub(crate) const REFUSED_NOT_VISIBLE: &str = "not_visible";

/// A row the server refused because this account is a developer that may not write it: the row goes (with what hangs
/// on it, by ON DELETE CASCADE) and so does a pending purge of it, without pushing anything (the caller holds stamping
/// suppression). A row something here still points at (a column with tasks) can't go: it is marked clean instead, so
/// it is not pushed again and again.
fn drop_refused(conn: &Connection, entity: &str, id: &str, ws: &str) -> Result<()> {
    let Some(table) = static_table(entity) else {
        return Ok(());
    };
    conn.execute(
        "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2",
        params![table, id],
    )?;
    if row_workspace(conn, table, id)?.as_deref() != Some(ws) {
        return Ok(());
    }
    if is_referenced(conn, table, id)? {
        conn.execute(&format!("UPDATE {table} SET dirty = 0 WHERE id = ?1"), [id])?;
    } else {
        conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])?;
    }
    Ok(())
}

/// A pulled record this account may not see (`hidden`, a developer's pull): its copy here goes with what hangs on it
/// (a task's assignee rows, updates and field values, by ON DELETE CASCADE), and so does a pending purge of it.
/// Nothing is pushed (stamping is suppressed while the inbox applies) and no purge is remembered, so the row comes
/// back when it is visible again. Only tasks and their children are ever hidden; a row something still points at is
/// left alone.
fn hide_local(conn: &Connection, spec: &EntitySpec, rec: &SyncRecord) -> Result<Outcome> {
    conn.execute(
        "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2",
        params![spec.table, rec.id],
    )?;
    if row_workspace(conn, spec.table, &rec.id)?.is_none()
        || is_referenced(conn, spec.table, &rec.id)?
    {
        return Ok(Outcome::Ignored);
    }
    conn.execute(
        &format!("DELETE FROM {} WHERE id = ?1", spec.table),
        [&rec.id],
    )?;
    Ok(Outcome::Purged)
}

/// The workspace the row `id` of `table` belongs to, when the row exists.
fn row_workspace(conn: &Connection, table: &str, id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {} FROM {table} WHERE id = ?1",
            workspace_column(table)
        ))?
        .query_row([id], |r| r.get(0))
        .optional()?)
}

/// A rejected push: replaces the row with the server's version as it is, without merging (its own stamps are
/// newer and would win again). A version whose column or type is missing here goes through the inbox instead.
fn replace_with(conn: &Connection, rec: &SyncRecord) -> Result<()> {
    let Some(spec) = codec::spec(&rec.entity) else {
        return Ok(());
    };
    if !Hlc::is_valid(&rec.hlc) || rec.id.is_empty() {
        return Ok(());
    }
    if row_workspace(conn, spec.table, &rec.id)?.is_some_and(|ws| ws != rec.workspace_id) {
        tracing::warn!(entity = %rec.entity, id = %rec.id, "a rejected record names a row of another workspace");
        return Ok(());
    }
    match rec.data_object() {
        None => {
            let mut ignored = ApplyStats::default();
            write_winner(conn, spec, rec, true, &mut ignored)?;
        }
        Some(data) => {
            let data = codec::canonical(spec, data);
            match check_refs(
                conn,
                spec,
                &rec.workspace_id,
                &rec.id,
                &data,
                &PurgedIds::default(),
            )? {
                Refs::Ok => {
                    let full = rec.clone().with_complete_fields();
                    codec::write_version(conn, spec, &full, &data, false, true)?;
                }
                Refs::Missing => return stage(conn, rec),
                Refs::Malformed | Refs::Gone => return Ok(()),
            }
        }
    }
    conn.execute(
        "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2",
        params![spec.table, rec.id],
    )?;
    Ok(())
}

/// Puts one server record in the inbox (replacing an earlier copy with the same `server_seq`). A record without
/// a `server_seq` (never sent by a correct server) gets a negative one so it is still applied.
pub(crate) fn stage(conn: &Connection, rec: &SyncRecord) -> Result<()> {
    let seq = match rec.server_seq {
        Some(s) => s,
        None => conn.query_row(
            "SELECT min(coalesce(min(server_seq), 0), 0) - 1 FROM sync_inbox",
            [],
            |r| r.get(0),
        )?,
    };
    let json = serde_json::to_string(rec)
        .map_err(|e| Error::Invalid(format!("Can't store a pulled record: {e}")))?;
    conn.prepare_cached(
        "INSERT OR REPLACE INTO sync_inbox (server_seq, entity, id, record) VALUES (?1, ?2, ?3, ?4)",
    )?
    .execute(params![seq, rec.entity, rec.id, json])?;
    Ok(())
}

/// Stages one pull page of `workspace` (`None` = the personal one) and moves that workspace's cursor, in the
/// caller's transaction (crash-safe resume).
pub(crate) fn stage_page(
    conn: &Connection,
    workspace: Option<&str>,
    since: i64,
    page: &PullResponse,
) -> Result<()> {
    for rec in &page.records {
        stage(conn, rec)?;
    }
    let cursor = page.next_seq.max(since);
    match workspace {
        None => state::set(conn, state::LAST_PULLED_SEQ, &cursor.to_string())?,
        Some(ws) => {
            conn.execute(
                "UPDATE projects SET last_pulled_seq = ?2 WHERE workspace_id = ?1",
                params![ws, cursor],
            )?;
        }
    }
    Ok(())
}

/// The outcome of merging one record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Applied,
    Purged,
    Clean,
    Ignored,
    Parked,
    Skipped,
}

/// `(hlc, device_id, workspace_id)` of a pending purge.
fn pending_purge(
    conn: &Connection,
    table: &str,
    id: &str,
) -> Result<Option<(String, String, String)>> {
    Ok(conn
        .prepare_cached(
            "SELECT hlc, device_id, workspace_id FROM sync_purged WHERE entity = ?1 AND id = ?2",
        )?
        .query_row(params![table, id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?)
}

/// Whether something still points at a row that a remote purge wants to delete.
fn is_referenced(conn: &Connection, table: &str, id: &str) -> Result<bool> {
    let sql = match table {
        "workspaces" => return Ok(true),
        "people" => "SELECT 1 FROM board_task_assignees WHERE person_id = ?1 LIMIT 1",
        "board_columns" => "SELECT 1 FROM board_tasks WHERE column_id = ?1 LIMIT 1",
        "board_task_types" => "SELECT 1 FROM board_tasks WHERE type_id = ?1 LIMIT 1",
        // Nothing else points at a task or a custom field: a task's assignee rows and updates, and the field values
        // of either, go with it (ON DELETE CASCADE; stamping is suppressed while remote versions are applied, so
        // their deletion pushes nothing). Nothing points at a note, an update or a value.
        _ => return Ok(false),
    };
    Ok(conn
        .prepare_cached(sql)?
        .query_row([id], |_| Ok(()))
        .optional()?
        .is_some())
}

enum Refs {
    Ok,
    /// Something it points at is not here (yet): park the record.
    Missing,
    Malformed,
    /// It points at a row deleted for good here: it can never apply.
    Gone,
}

/// Whether the row `id` of `table` (task or field) that a record of the workspace `ws` points at is here, in `ws`;
/// deleted for good (its purge waits here or was seen by this apply, `purged`); or not here (yet): a row of another
/// workspace counts as missing.
fn check_target(
    conn: &Connection,
    table: &str,
    id: &str,
    ws: &str,
    purged: &HashSet<String>,
) -> Result<Refs> {
    if id.is_empty() {
        return Ok(Refs::Malformed);
    }
    Ok(match row_workspace(conn, table, id)? {
        Some(home) if home == ws => Refs::Ok,
        Some(_) => Refs::Missing,
        None if purged.contains(id) || pending_purge(conn, table, id)?.is_some() => Refs::Gone,
        None => Refs::Missing,
    })
}

/// A record of the workspace `ws` needs what it points at to be here, in `ws` (a row of another workspace counts as
/// missing): a task its column and (when set) its type; an update its task; a field value its task and its field, and
/// the deterministic id of that pair (so a task has one value per field); a drawing element its drawing. `purged`:
/// rows whose purge record the current apply has seen.
fn check_refs(
    conn: &Connection,
    spec: &EntitySpec,
    ws: &str,
    id: &str,
    data: &Map<String, Value>,
    purged: &PurgedIds,
) -> Result<Refs> {
    if spec.table == "board_task_updates" {
        let task = codec::text_field(spec, data, "task_id").unwrap_or_default();
        return check_target(conn, "board_tasks", &task, ws, &purged.tasks);
    }
    if spec.table == "board_field_values" {
        let task = codec::text_field(spec, data, "task_id").unwrap_or_default();
        let field = codec::text_field(spec, data, "field_id").unwrap_or_default();
        if id != crate::board::field_value_id(ws, &task, &field) {
            return Ok(Refs::Malformed);
        }
        let task = check_target(conn, "board_tasks", &task, ws, &purged.tasks)?;
        let field = check_target(conn, "board_fields", &field, ws, &purged.fields)?;
        return Ok(match (task, field) {
            (Refs::Malformed, _) | (_, Refs::Malformed) => Refs::Malformed,
            (Refs::Gone, _) | (_, Refs::Gone) => Refs::Gone,
            (Refs::Missing, _) | (_, Refs::Missing) => Refs::Missing,
            _ => Refs::Ok,
        });
    }
    if spec.table == "drawing_elements" {
        let drawing = codec::text_field(spec, data, "drawing_id").unwrap_or_default();
        return check_target(conn, "drawings", &drawing, ws, &purged.drawings);
    }
    if spec.table != "board_tasks" {
        return Ok(Refs::Ok);
    }
    let column = codec::text_field(spec, data, "column_id").unwrap_or_default();
    if column.is_empty() {
        return Ok(Refs::Malformed);
    }
    if row_workspace(conn, "board_columns", &column)?.as_deref() != Some(ws) {
        return Ok(Refs::Missing);
    }
    if let Some(type_id) = codec::text_field(spec, data, "type_id") {
        if row_workspace(conn, "board_task_types", &type_id)?.as_deref() != Some(ws) {
            return Ok(Refs::Missing);
        }
    }
    Ok(Refs::Ok)
}

/// Writes a winning remote version as it is (clean): the row, or the deletion of a purge.
fn write_winner(
    conn: &Connection,
    spec: &EntitySpec,
    rec: &SyncRecord,
    had_row: bool,
    stats: &mut ApplyStats,
) -> Result<Outcome> {
    match rec.data.as_ref() {
        None => {
            if !had_row {
                return Ok(Outcome::Purged);
            }
            if is_referenced(conn, spec.table, &rec.id)? {
                // Deleting it would break a reference (rows here still point at it): keep it as a deleted row
                // carrying the purge's version. Its other fields keep their stamps (written out before the row's
                // stamp changes); tasks left in a deleted column are repaired afterwards.
                let mut fields = codec::encode(conn, spec, &rec.id)?
                    .and_then(|(r, _)| r.fields)
                    .unwrap_or_default();
                fields.insert(DELETED.to_string(), rec.stamp());
                let json = codec::field_hlcs_json(spec, Some(&fields), &rec.stamp());
                conn.execute(
                    &format!(
                        "UPDATE {} SET deleted = 1, hlc = ?2, device_id = ?3, version = ?4, dirty = 0,
                             field_hlcs = ?5 WHERE id = ?1",
                        spec.table
                    ),
                    params![rec.id, rec.hlc, rec.device_id, rec.version, json],
                )?;
                return Ok(Outcome::Applied);
            }
            conn.execute(
                &format!("DELETE FROM {} WHERE id = ?1", spec.table),
                [&rec.id],
            )?;
            Ok(Outcome::Purged)
        }
        Some(Value::Object(data)) => {
            let data = codec::canonical(spec, data);
            match check_refs(
                conn,
                spec,
                &rec.workspace_id,
                &rec.id,
                &data,
                &stats.purged_ids,
            )? {
                Refs::Ok => {}
                Refs::Missing => return Ok(Outcome::Parked),
                Refs::Malformed => return Ok(Outcome::Skipped),
                Refs::Gone => return Ok(Outcome::Ignored),
            }
            let full = rec.clone().with_complete_fields();
            stats.unknown_assignees += codec::write_version(conn, spec, &full, &data, false, true)?;
            Ok(Outcome::Applied)
        }
        Some(_) => Ok(Outcome::Skipped),
    }
}

/// A remote version as this database can store it: its known fields in the row's representation, a task's assignees
/// without the person ids its workspace lacks here (the row could not hold them), and its `fields` complete. Comparing
/// with this, a value stored without what it could not hold is never taken for a change to push.
fn canonical_remote(conn: &Connection, spec: &EntitySpec, rec: &SyncRecord) -> Result<SyncRecord> {
    let mut out = rec.clone().with_complete_fields();
    if let Some(data) = rec.data_object() {
        let mut data = codec::canonical(spec, data);
        if let Some(Value::Array(ids)) = data.get_mut(ASSIGNEES).filter(|_| spec.assignees) {
            let mut kept = Vec::with_capacity(ids.len());
            for id in ids.drain(..) {
                if let Some(person) = id.as_str() {
                    if codec::is_person_of(conn, person, &rec.workspace_id)? {
                        kept.push(id);
                    }
                }
            }
            *ids = kept;
        }
        out.data = Some(Value::Object(data));
    }
    Ok(out)
}

/// Whether `a` and `b` differ for this client: in their record stamp, or in the value or stamp of `deleted` or of a
/// key the row stores. A version lacking a key reads as holding its column default at its record stamp, so a key only
/// newer clients write (absent from a version an older client made) is no difference while this row still holds
/// its default from that version. Likewise a key holding its default at [`UNSET_STAMP`] (a key this device never
/// set, see migration 0006) reads as lacking it, so re-applying a version that lacks the key is no change to push.
fn differs(spec: &EntitySpec, a: &SyncRecord, b: &SyncRecord) -> bool {
    let (Some(da), Some(db)) = (a.data_object(), b.data_object()) else {
        return !(a.is_purge() && b.is_purge() && a.stamp() == b.stamp());
    };
    if a.stamp() != b.stamp()
        || a.deleted != b.deleted
        || a.field_stamp(DELETED) != b.field_stamp(DELETED)
    {
        return true;
    }
    let read = |rec: &SyncRecord, data: &Map<String, Value>, key: &str| {
        let default = codec::default_value(spec, key);
        match data.get(key) {
            Some(v) => match rec.field_stamp(key) {
                Some(s) if s == UNSET_STAMP && *v == default => (default, rec.stamp()),
                Some(s) => (v.clone(), s),
                None => (v.clone(), rec.stamp()),
            },
            None => (default, rec.stamp()),
        }
    };
    spec.wire_keys()
        .into_iter()
        .filter(|k| *k != DELETED)
        .any(|k| read(a, da, k) != read(b, db, k))
}

/// Merges one remote record into the database (`docs/sync-protocol.md` → Sync cycle, step 4). The caller holds
/// stamping suppression. `personal`: the personal workspace; `projects`: the projects this database holds.
fn merge_one(
    conn: &Connection,
    personal: &str,
    projects: &HashSet<String>,
    own_device: &str,
    rec: &SyncRecord,
    stats: &mut ApplyStats,
) -> Result<Outcome> {
    let Some(spec) = codec::spec(&rec.entity) else {
        return Ok(Outcome::Skipped);
    };
    if !Hlc::is_valid(&rec.hlc) || rec.id.is_empty() {
        return Ok(Outcome::Skipped);
    }
    let ws = rec.workspace_id.as_str();
    if ws != personal && !projects.contains(ws) {
        tracing::warn!(entity = %rec.entity, id = %rec.id, workspace = %ws,
            "dropping a record of a workspace this database does not hold");
        return Ok(Outcome::Skipped);
    }
    if (spec.table == "workspaces" && rec.id != ws)
        || (PERSONAL_ONLY.contains(&spec.table) && ws != personal)
    {
        return Ok(Outcome::Skipped);
    }
    if row_workspace(conn, spec.table, &rec.id)?.is_some_and(|local| local != ws) {
        tracing::warn!(entity = %rec.entity, id = %rec.id,
            "dropping a record whose id belongs to a row of another workspace");
        return Ok(Outcome::Skipped);
    }
    if rec.hidden {
        return hide_local(conn, spec, rec);
    }
    clock().observe_str(&rec.hlc);
    if let Some((local, dirty)) = codec::encode(conn, spec, &rec.id)? {
        let remote = canonical_remote(conn, spec, rec)?;
        let result = merge_records(&local, &remote);
        let Some(data) = result.data_object() else {
            // A purge that wins over the row.
            return write_winner(conn, spec, rec, true, stats);
        };
        // The row is dirty exactly when the result differs from the server's version: then the server lacks
        // something of it, which the next push sends. That holds for a clean row too (a version that beat a purge
        // on the server, stored whole, may lack a newer field of ours) and for a key the server's version lacks.
        let push = differs(spec, &result, &remote);
        if !differs(spec, &result, &local) {
            // Nothing to write.
            if push != dirty {
                conn.execute(
                    &format!("UPDATE {} SET dirty = ?2 WHERE id = ?1", spec.table),
                    params![rec.id, push],
                )?;
            }
            return Ok(if push {
                Outcome::Ignored
            } else {
                Outcome::Clean
            });
        }
        match check_refs(conn, spec, ws, &rec.id, data, &stats.purged_ids)? {
            Refs::Ok => {}
            Refs::Missing => return Ok(Outcome::Parked),
            Refs::Malformed => return Ok(Outcome::Skipped),
            Refs::Gone => return Ok(Outcome::Ignored),
        }
        let local_assignees = local.data_object().and_then(|d| d.get(ASSIGNEES));
        let replace = spec.assignees && data.get(ASSIGNEES) != local_assignees;
        stats.unknown_assignees += codec::write_version(conn, spec, &result, data, push, replace)?;
        return Ok(Outcome::Applied);
    }
    if let Some((hlc, device, purge_ws)) = pending_purge(conn, spec.table, &rec.id)? {
        if purge_ws != ws {
            tracing::warn!(entity = %rec.entity, id = %rec.id,
                "dropping a record whose id belongs to a purge of another workspace");
            return Ok(Outcome::Skipped);
        }
        let device = if device.is_empty() {
            own_device.to_string()
        } else {
            device
        };
        let remote = (rec.hlc.as_str(), rec.device_id.as_str());
        return match remote.cmp(&(hlc.as_str(), device.as_str())) {
            std::cmp::Ordering::Greater => {
                let out = write_winner(conn, spec, rec, false, stats)?;
                if !matches!(out, Outcome::Parked | Outcome::Skipped) {
                    conn.execute(
                        "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2",
                        params![spec.table, rec.id],
                    )?;
                }
                Ok(out)
            }
            std::cmp::Ordering::Equal => {
                conn.execute(
                    "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2",
                    params![spec.table, rec.id],
                )?;
                Ok(Outcome::Clean)
            }
            std::cmp::Ordering::Less => Ok(Outcome::Ignored),
        };
    }
    if rec.data.is_none() {
        return Ok(Outcome::Ignored);
    }
    write_winner(conn, spec, rec, false, stats)
}

/// Whether a parked record would still change what is stored here now.
fn still_wins(conn: &Connection, own_device: &str, rec: &SyncRecord) -> Result<bool> {
    let Some(spec) = codec::spec(&rec.entity) else {
        return Ok(false);
    };
    if let Some((local, _)) = codec::encode(conn, spec, &rec.id)? {
        let result = merge_records(&local, &canonical_remote(conn, spec, rec)?);
        return Ok(result.is_purge() || differs(spec, &result, &local));
    }
    Ok(match pending_purge(conn, spec.table, &rec.id)? {
        Some((h, d, _)) => {
            let d = if d.is_empty() {
                own_device.to_string()
            } else {
                d
            };
            (rec.hlc.as_str(), rec.device_id.as_str()) > (h.as_str(), d.as_str())
        }
        None => true,
    })
}

/// Applies the whole inbox in one transaction, stamping suppressed, sorted by entity dependency order then
/// `server_seq`, with foreign keys checked at commit. Records whose column, type, task or field is missing stay in the
/// inbox; everything else is removed from it.
pub(crate) fn apply_inbox(store: &mut Store) -> Result<ApplyStats> {
    let personal = store.workspace_id().to_string();
    let own_device = state::device_id(store)?;
    let _quiet = store.sync_suppression().suppress();
    store.write(|tx| {
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        let projects: HashSet<String> = crate::projects::held_projects(tx)?.into_iter().collect();
        let rows: Vec<(i64, String)> = {
            let mut stmt = tx.prepare("SELECT server_seq, record FROM sync_inbox")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut stats = ApplyStats::default();
        let mut todo: Vec<(usize, i64, SyncRecord)> = Vec::with_capacity(rows.len());
        for (seq, json) in rows {
            let parsed = serde_json::from_str::<SyncRecord>(&json).ok();
            match parsed.and_then(|r| entity_rank(&r.entity).map(|rank| (rank, r))) {
                Some((rank, rec)) => todo.push((rank, seq, rec)),
                None => {
                    tracing::warn!(
                        seq,
                        "skipping a pulled record of an unknown entity or shape"
                    );
                    tx.execute("DELETE FROM sync_inbox WHERE server_seq = ?1", [seq])?;
                    stats.skipped += 1;
                }
            }
        }
        todo.sort_by_key(|(rank, seq, _)| (*rank, *seq));
        let mut parked: Vec<(i64, SyncRecord)> = Vec::new();
        for (_, seq, rec) in todo {
            let outcome = merge_one(tx, &personal, &projects, &own_device, &rec, &mut stats)?;
            if rec.is_purge() && !matches!(outcome, Outcome::Skipped | Outcome::Parked) {
                if let Some(ids) = stats.purged_ids.set_mut(&rec.entity) {
                    ids.insert(rec.id.clone());
                }
            }
            match outcome {
                Outcome::Applied => stats.applied += 1,
                Outcome::Purged => stats.purged += 1,
                Outcome::Clean => stats.clean += 1,
                Outcome::Ignored => stats.ignored += 1,
                Outcome::Skipped => {
                    tracing::warn!(entity = %rec.entity, id = %rec.id, "skipping a pulled record");
                    stats.skipped += 1;
                }
                Outcome::Parked => {
                    parked.push((seq, rec));
                    continue;
                }
            }
            tx.execute("DELETE FROM sync_inbox WHERE server_seq = ?1", [seq])?;
        }
        // A parked version that a later record of the same row has since covered is not needed any more.
        for (seq, rec) in parked {
            if still_wins(tx, &own_device, &rec)? {
                stats.parked += 1;
            } else {
                tx.execute("DELETE FROM sync_inbox WHERE server_seq = ?1", [seq])?;
                stats.ignored += 1;
            }
        }
        Ok(stats)
    })
}

/// For every board of the database (the personal workspace and every project): restores a column when none is
/// left, then moves live tasks out of deleted or missing columns (ordinary, stamped writes). Returns how many rows it
/// changed (a restored column counts as one).
pub(crate) fn repair(store: &mut Store) -> Result<usize> {
    let personal = store.workspace_id().to_string();
    store.write(|tx| {
        let mut changed = 0;
        let mut boards = vec![personal.clone()];
        boards.extend(crate::projects::held_projects(tx)?);
        for ws in boards {
            let restored = crate::board::restore_a_column_if_none_left(tx, &ws)?;
            changed += usize::from(restored) + crate::board::rehome_orphan_tasks(tx, &ws)?;
        }
        Ok(changed)
    })
}

/// The deterministic id of a seeded row of an account (`docs/sync-protocol.md` → Account databases): UUID v5 with
/// the workspace id as namespace and `"<table>/<name>"` as name.
pub fn seed_id(workspace_id: &str, table: &str, name: &str) -> String {
    let namespace = uuid::Uuid::parse_str(workspace_id).unwrap_or_else(|_| {
        // The server always issues UUIDs; anything else still gets a stable namespace.
        uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, workspace_id.as_bytes())
    });
    uuid::Uuid::new_v5(&namespace, format!("{table}/{name}").as_bytes()).to_string()
}

/// After the first successful pull of an account database: when the account turned out to be new (the server
/// had no record at all), writes the workspace row and seeds the default board with deterministic ids; then sets
/// `first_pull_done`. One transaction. Returns whether it seeded.
///
/// The seeded rows carry the **lowest** HLC ([`Hlc::ZERO`]; dirty, so they are pushed; version 1; this device's
/// id), written with stamping suppressed: any real edit, made anywhere, outranks a default — e.g. a column renamed
/// on a device whose seed was never pushed is not undone by another device seeding the still-empty account later.
/// Two devices' seeds have the same ids and names and tie on the HLC; the device id settles them.
pub(crate) fn finish_first_pull(store: &mut Store) -> Result<bool> {
    let ws = store.workspace_id().to_string();
    let device = state::device_id(store)?;
    let _quiet = store.sync_suppression().suppress();
    store.write(|tx| {
        if state::get(tx, state::FIRST_PULL_DONE)?.is_some() {
            return Ok(false);
        }
        let cursor = state::get_i64(tx, state::LAST_PULLED_SEQ)?.unwrap_or(0);
        let new_account = cursor == 0;
        if new_account {
            let now = crate::now_ms();
            let zero = Hlc::ZERO.to_string();
            // Over the placeholder row only (never over a real version).
            tx.execute(
                "INSERT INTO workspaces (id, name, created_at, updated_at, hlc, dirty, version, device_id)
                 VALUES (?1, 'Personal', ?2, ?2, ?3, 1, 1, ?4)
                 ON CONFLICT (id) DO UPDATE SET name = excluded.name, updated_at = excluded.updated_at,
                     hlc = excluded.hlc, dirty = 1, version = 1, device_id = excluded.device_id, field_hlcs = ''
                 WHERE workspaces.hlc IN ('', ?3)",
                params![ws, now, zero, device],
            )?;
            let seeded =
                crate::board::seed_with_ids(tx, &ws, |table, name| seed_id(&ws, table, name))?;
            for (table, id) in seeded {
                tx.execute(
                    &format!(
                        "UPDATE {table} SET hlc = ?2, dirty = 1, version = 1, device_id = ?3, field_hlcs = ''
                         WHERE id = ?1"
                    ),
                    params![id, zero, device],
                )?;
            }
            tracing::info!(workspace = %ws, "new account: seeded the default board");
        }
        state::set(tx, state::FIRST_PULL_DONE, "1")?;
        Ok(new_account)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{self, NewTask, TaskPatch};
    use crate::sync::wire::{PushAccepted, PushMerged, PushRefused, PushRejected};

    const WS: &str = "0190a5d0-0000-7000-8000-00000000000a";

    fn account() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open_account(&dir.path().join("a.db"), WS).unwrap();
        // A new account: its default board.
        finish_first_pull(&mut store).unwrap();
        (dir, store)
    }

    fn task(store: &mut Store, title: &str) -> String {
        board::create_task(
            store,
            None,
            NewTask {
                title: title.into(),
                ..Default::default()
            },
        )
        .unwrap()
        .id
    }

    fn dirty(store: &Store, table: &str, id: &str) -> bool {
        store
            .conn()
            .query_row(
                &format!("SELECT dirty FROM {table} WHERE id = ?1"),
                [id],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
            != 0
    }

    fn count(store: &Store, sql: &str) -> i64 {
        store.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// A developer's pull hides a task assigned to someone else now: the copy here goes with its update, nothing is
    /// pushed, and the task comes back whole when it is visible again (`docs/sync-protocol.md` → Roles).
    #[test]
    fn a_hidden_record_takes_the_row_away_without_pushing_anything() {
        let (_dir, mut store) = account();
        let t = task(&mut store, "Someone else's now");
        board::add_task_update(
            &mut store,
            None,
            &t,
            board::NewTaskUpdate {
                text: "Started".into(),
                ..Default::default()
            },
        )
        .unwrap();
        store
            .conn()
            .execute_batch(
                "UPDATE board_tasks SET dirty = 0; UPDATE board_task_updates SET dirty = 0;",
            )
            .unwrap();
        let spec = codec::spec("board_tasks").unwrap();
        let (mut whole, _) = codec::encode(store.conn(), spec, &t).unwrap().unwrap();
        let workspaces: HashSet<String> = [WS.to_string()].into();
        let dirty_before = dirty_keys(store.conn(), &workspaces).unwrap().len();

        let hidden = SyncRecord {
            entity: "board_tasks".into(),
            id: t.clone(),
            workspace_id: WS.into(),
            data: None,
            fields: None,
            version: 9,
            hlc: clock().tick().to_string(),
            deleted: false,
            device_id: "server".into(),
            server_seq: Some(50),
            updated_at: Some(1),
            hidden: true,
        };
        assert!(!hidden.is_purge());
        stage(store.conn(), &hidden).unwrap();
        let stats = apply_inbox(&mut store).unwrap();
        assert_eq!(stats.purged, 1, "{stats:?}");
        assert!(
            stats.purged_ids.tasks.is_empty(),
            "a hidden task is not purged"
        );
        assert_eq!(count(&store, "SELECT count(*) FROM board_tasks"), 0);
        assert_eq!(count(&store, "SELECT count(*) FROM board_task_updates"), 0);
        assert_eq!(count(&store, "SELECT count(*) FROM sync_purged"), 0);
        let dirty_after = dirty_keys(store.conn(), &workspaces).unwrap().len();
        assert!(dirty_after <= dirty_before, "nothing new to push");

        // Assigned again: the server sends it whole, and it is here again.
        whole.server_seq = Some(51);
        whole.hlc = clock().tick().to_string();
        whole.fields = None;
        stage(store.conn(), &whole).unwrap();
        apply_inbox(&mut store).unwrap();
        assert_eq!(count(&store, "SELECT count(*) FROM board_tasks"), 1);
    }

    /// The server refuses a developer's rows it may not write: those go here too (a pending purge with them), any
    /// other refusal leaves the row as it is.
    #[test]
    fn rows_a_developer_may_not_write_go_when_refused() {
        let (_dir, mut store) = account();
        let forbidden = task(&mut store, "Not assigned to me");
        let not_visible = task(&mut store, "Someone else's");
        let other = task(&mut store, "Elsewhere");
        let device = state::device_id(&store).unwrap();
        let workspaces: HashSet<String> = [WS.to_string()].into();
        let keys = dirty_keys(store.conn(), &workspaces).unwrap();
        let pushed = encode_keys(store.conn(), &keys, &device).unwrap();
        let refused = |id: &str, reason: &str| PushRefused {
            entity: "board_tasks".into(),
            id: id.into(),
            workspace_id: WS.into(),
            reason: reason.into(),
        };
        let resp = PushResponse {
            accepted: vec![],
            merged: vec![],
            rejected: vec![],
            refused: vec![
                refused(&forbidden, REFUSED_FORBIDDEN),
                refused(&not_visible, REFUSED_NOT_VISIBLE),
                refused(&other, "not_member"),
            ],
        };
        let stats = {
            let _quiet = store.sync_suppression().suppress();
            store
                .write(|tx| apply_push_result(tx, &pushed, &resp))
                .unwrap()
        };
        assert_eq!(stats.refused, 3);
        let ids: Vec<String> = board::list_tasks(&store, None, &Default::default())
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(ids, std::slice::from_ref(&other));
        assert!(dirty(&store, "board_tasks", &other));
        assert_eq!(count(&store, "SELECT count(*) FROM sync_purged"), 0);
    }

    #[test]
    fn push_results_are_applied_per_outcome() {
        let (_dir, mut store) = account();
        let accepted = task(&mut store, "Accepted");
        let merged = task(&mut store, "Merged, edited meanwhile");
        let merged_clean = task(&mut store, "Merged");
        let refused = task(&mut store, "Refused");
        let device = state::device_id(&store).unwrap();
        let workspaces: HashSet<String> = [WS.to_string()].into();
        let keys = dirty_keys(store.conn(), &workspaces).unwrap();
        let pushed = encode_keys(store.conn(), &keys, &device).unwrap();
        let find = |id: &str| pushed.iter().find(|r| r.id == id).unwrap().clone();

        // Another device changed the title of two of them later; the server merged that with our push.
        let other_title = |id: &str, seq: i64| {
            let mut r = find(id);
            let later = clock().tick().to_string();
            r.data.as_mut().unwrap()["title"] =
                Value::String(format!("{id}: from the other device"));
            r.fields
                .as_mut()
                .unwrap()
                .insert("title".into(), format!("{later}/other"));
            r.hlc = later;
            r.device_id = "other".into();
            r.server_seq = Some(seq);
            r
        };
        let server_merged = other_title(&merged, 7);
        let server_merged_clean = other_title(&merged_clean, 8);
        // An editor may not change a project's name: the server's version replaces ours as it is.
        let mut ws_rec = find(WS);
        ws_rec.data.as_mut().unwrap()["name"] = Value::String("Server name".into());
        ws_rec.hlc = Hlc::ZERO.to_string();
        ws_rec.device_id = "server".into();
        ws_rec.fields = None;
        ws_rec.server_seq = Some(3);
        let resp = PushResponse {
            accepted: vec![PushAccepted {
                entity: "board_tasks".into(),
                id: accepted.clone(),
                server_seq: 5,
            }],
            merged: vec![
                PushMerged {
                    entity: "board_tasks".into(),
                    id: merged.clone(),
                    server_record: server_merged,
                },
                PushMerged {
                    entity: "board_tasks".into(),
                    id: merged_clean.clone(),
                    server_record: server_merged_clean,
                },
            ],
            rejected: vec![PushRejected {
                entity: "workspaces".into(),
                id: WS.into(),
                server_record: ws_rec,
            }],
            refused: vec![PushRefused {
                entity: "board_tasks".into(),
                id: refused.clone(),
                workspace_id: WS.into(),
                reason: "not_member".into(),
            }],
        };
        let stats = {
            let _quiet = store.sync_suppression().suppress();
            store
                .write(|tx| apply_push_result(tx, &pushed, &resp))
                .unwrap()
        };
        assert_eq!(
            stats,
            PushStats {
                accepted: 1,
                merged: 2,
                rejected: 1,
                refused: 1
            }
        );
        assert!(!dirty(&store, "board_tasks", &accepted));
        assert!(
            dirty(&store, "board_tasks", &refused),
            "a refused row is left as it is"
        );
        let (name, hlc, is_dirty, field_hlcs): (String, String, i64, String) = store
            .conn()
            .query_row(
                "SELECT name, hlc, dirty, field_hlcs FROM workspaces WHERE id = ?1",
                [WS],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            (name.as_str(), hlc.as_str(), is_dirty, field_hlcs.as_str()),
            ("Server name", "000000000000000-00000", 0, ""),
            "rejected: replaced as it is"
        );

        // Merged results wait in the inbox; meanwhile the description of one of them is edited here.
        assert_eq!(
            store
                .conn()
                .query_row("SELECT count(*) FROM sync_inbox", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            2
        );
        board::update_task(
            &mut store,
            None,
            &merged,
            TaskPatch {
                description: Some("Edited meanwhile".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let applied = apply_inbox(&mut store).unwrap();
        assert_eq!(applied.applied, 2, "{applied:?}");
        let t = board::get_task(&store, None, &merged).unwrap();
        assert_eq!(t.title, format!("{merged}: from the other device"));
        assert_eq!(t.description, "Edited meanwhile");
        assert!(
            dirty(&store, "board_tasks", &merged),
            "holds a change the server has not seen"
        );
        let t = board::get_task(&store, None, &merged_clean).unwrap();
        assert_eq!(t.title, format!("{merged_clean}: from the other device"));
        assert!(
            !dirty(&store, "board_tasks", &merged_clean),
            "equal to the server's result"
        );
        // The merged row is pushed again with every field's own stamp: the server's title, our description.
        let (rec, _) = codec::encode(store.conn(), codec::spec("board_tasks").unwrap(), &merged)
            .unwrap()
            .unwrap();
        let f = rec.fields.unwrap();
        assert!(f["title"].ends_with("/other"));
        assert_eq!(f["description"], rec_stamp(&rec.hlc, &rec.device_id));
    }

    fn rec_stamp(hlc: &str, device: &str) -> String {
        super::super::fields::stamp(hlc, device)
    }

    #[test]
    fn records_of_workspaces_this_database_does_not_hold_are_dropped() {
        let (_dir, mut store) = account();
        let mine = task(&mut store, "Mine");
        let spec = codec::spec("board_tasks").unwrap();
        let (rec, _) = codec::encode(store.conn(), spec, &mine).unwrap().unwrap();
        let later = clock().tick().to_string();
        let mut stranger = rec.clone();
        stranger.workspace_id = "not-a-project-here".into();
        stranger.hlc = later.clone();
        stranger.fields = None;
        stranger.server_seq = Some(1);
        stranger.data.as_mut().unwrap()["title"] = Value::String("Hijacked".into());
        let mut note = rec.clone();
        note.entity = "notes".into();
        note.id = "n1".into();
        note.workspace_id = "also-unknown".into();
        note.server_seq = Some(2);
        store
            .write(|tx| {
                stage(tx, &stranger)?;
                stage(tx, &note)
            })
            .unwrap();
        let stats = apply_inbox(&mut store).unwrap();
        assert_eq!(stats.skipped, 2, "{stats:?}");
        assert_eq!(board::get_task(&store, None, &mine).unwrap().title, "Mine");
    }
}
