//! The local (blocking) steps of a sync cycle (`docs/sync-protocol.md` → Sync cycle): collect and encode local
//! changes, apply push results, stage pulled pages in `sync_inbox`, apply the inbox in dependency order (last
//! writer wins by `(hlc, device_id)`), repair tasks left in a deleted column, and seed a new account.
//!
//! Every function runs on the sync engine's own connection.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{Map, Value};

use super::codec::{self, EntitySpec};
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
    /// Remote versions written (inserts and updates, soft deletes included).
    pub applied: usize,
    /// Rows deleted for good because of a remote purge.
    pub purged: usize,
    /// Our own versions that came back (rows marked clean).
    pub clean: usize,
    /// Older than the local version.
    pub ignored: usize,
    /// Left in the inbox because a column or type they reference is missing.
    pub parked: usize,
    /// Dropped: unknown entity, malformed record, another workspace.
    pub skipped: usize,
    /// Assignee ids skipped because the person is unknown here.
    pub unknown_assignees: usize,
    /// The tasks and notes whose purge record was applied or ignored.
    pub purged_ids: PurgedIds,
}

/// Ids of the tasks and notes whose purge record (`data: null`) the apply step applied or ignored. A purge of a row
/// that doesn't exist here leaves no trace in the database, so this is what keeps the copy of the local profile, which
/// runs right after the first complete pull, from bringing such a task or note back (`docs/sync-protocol.md` →
/// Copying local data into an account).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PurgedIds {
    pub tasks: HashSet<String>,
    pub notes: HashSet<String>,
}

impl PurgedIds {
    /// The set of `entity` (`None` for entities the copy doesn't need).
    fn set_mut(&mut self, entity: &str) -> Option<&mut HashSet<String>> {
        match entity {
            "board_tasks" => Some(&mut self.tasks),
            "notes" => Some(&mut self.notes),
            _ => None,
        }
    }
}

/// What applying a push response did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PushStats {
    pub accepted: usize,
    pub rejected: usize,
}

fn static_table(entity: &str) -> Option<&'static str> {
    SYNCED_TABLES.iter().copied().find(|t| *t == entity)
}

/// Gives rows (and pending purges) whose `hlc` is not a valid HLC a fresh one, so they can be pushed and ordered.
/// Rows that were never stamped are marked dirty. The caller holds stamping suppression.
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
                &format!("UPDATE {table} SET hlc = ?2, dirty = 1, device_id = ?3 WHERE id = ?1"),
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

/// Dirty rows and pending purges, oldest change first. Purges of unknown entities are dropped.
pub(crate) fn dirty_keys(conn: &Connection) -> Result<Vec<DirtyKey>> {
    let mut keys = Vec::new();
    for table in SYNCED_TABLES {
        let mut stmt = conn.prepare(&format!("SELECT id, hlc FROM {table} WHERE dirty = 1"))?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, hlc) = row?;
            keys.push(DirtyKey {
                entity: table,
                id,
                hlc,
                purge: false,
            });
        }
    }
    let purges: Vec<(String, String, String)> = {
        let mut stmt = conn.prepare("SELECT entity, id, hlc FROM sync_purged")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (entity, id, hlc) in purges {
        match static_table(&entity) {
            Some(table) => keys.push(DirtyKey {
                entity: table,
                id,
                hlc,
                purge: true,
            }),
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

/// Encodes the current state of `keys`. Rows that are no longer dirty or no longer exist are left out.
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

/// Applies a push response: accepted rows are marked clean when their `hlc` is still the pushed one (edits made
/// meanwhile stay dirty), accepted purges are forgotten, and every rejected record's server version is staged in
/// the inbox (it goes through the normal apply step). The caller holds stamping suppression.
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
    for r in &resp.rejected {
        stage(conn, &r.server_record)?;
        stats.rejected += 1;
    }
    Ok(stats)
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

/// Stages one pull page and moves the cursor, in the caller's transaction (crash-safe resume).
pub(crate) fn stage_page(conn: &Connection, since: i64, page: &PullResponse) -> Result<()> {
    for rec in &page.records {
        stage(conn, rec)?;
    }
    state::set(
        conn,
        state::LAST_PULLED_SEQ,
        &page.next_seq.max(since).to_string(),
    )?;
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

/// `(hlc, device_id)` of a stored version.
type Version = (String, String);

/// The version a remote record is compared with: the local row, else a pending purge of the same id.
fn local_version(
    conn: &Connection,
    table: &str,
    id: &str,
) -> Result<(Option<Version>, Option<Version>)> {
    let row: Option<Version> = conn
        .prepare_cached(&format!("SELECT hlc, device_id FROM {table} WHERE id = ?1"))?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    if row.is_some() {
        return Ok((row, None));
    }
    let purge: Option<Version> = conn
        .prepare_cached("SELECT hlc, device_id FROM sync_purged WHERE entity = ?1 AND id = ?2")?
        .query_row(params![table, id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok((None, purge))
}

fn exists(conn: &Connection, table: &str, id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(&format!("SELECT 1 FROM {table} WHERE id = ?1"))?
        .query_row([id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Whether something still points at a row that a remote purge wants to delete.
fn is_referenced(conn: &Connection, table: &str, id: &str) -> Result<bool> {
    let sql = match table {
        "workspaces" => return Ok(true),
        "people" => "SELECT 1 FROM board_task_assignees WHERE person_id = ?1 LIMIT 1",
        "board_columns" => "SELECT 1 FROM board_tasks WHERE column_id = ?1 LIMIT 1",
        "board_task_types" => "SELECT 1 FROM board_tasks WHERE type_id = ?1 LIMIT 1",
        // Nothing points at a task (its assignee rows go with it) or at a note.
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
    Missing,
    Malformed,
}

/// A task needs its column and (when set) its type to exist here.
fn check_refs(conn: &Connection, spec: &EntitySpec, data: &Map<String, Value>) -> Result<Refs> {
    if spec.table != "board_tasks" {
        return Ok(Refs::Ok);
    }
    let column = codec::text_field(spec, data, "column_id").unwrap_or_default();
    if column.is_empty() {
        return Ok(Refs::Malformed);
    }
    if !exists(conn, "board_columns", &column)? {
        return Ok(Refs::Missing);
    }
    if let Some(type_id) = codec::text_field(spec, data, "type_id") {
        if !exists(conn, "board_task_types", &type_id)? {
            return Ok(Refs::Missing);
        }
    }
    Ok(Refs::Ok)
}

/// Writes a winning remote version: the row, or the deletion of a purge.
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
                // carrying the purge's version. Tasks left in a deleted column are repaired afterwards.
                conn.execute(
                    &format!(
                        "UPDATE {} SET deleted = 1, hlc = ?2, device_id = ?3, version = ?4, dirty = 0 WHERE id = ?1",
                        spec.table
                    ),
                    params![rec.id, rec.hlc, rec.device_id, rec.version],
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
            match check_refs(conn, spec, data)? {
                Refs::Ok => {}
                Refs::Missing => return Ok(Outcome::Parked),
                Refs::Malformed => return Ok(Outcome::Skipped),
            }
            stats.unknown_assignees += codec::write_remote(conn, spec, rec, data)?;
            Ok(Outcome::Applied)
        }
        Some(_) => Ok(Outcome::Skipped),
    }
}

/// Merges one record (last writer wins by `(hlc, device_id)`). The caller holds stamping suppression.
fn merge_one(
    conn: &Connection,
    workspace_id: &str,
    own_device: &str,
    rec: &SyncRecord,
    stats: &mut ApplyStats,
) -> Result<Outcome> {
    let Some(spec) = codec::spec(&rec.entity) else {
        return Ok(Outcome::Skipped);
    };
    if !Hlc::is_valid(&rec.hlc) || rec.id.is_empty() || rec.workspace_id != workspace_id {
        return Ok(Outcome::Skipped);
    }
    if spec.table == "workspaces" && rec.id != workspace_id {
        return Ok(Outcome::Skipped);
    }
    clock().observe_str(&rec.hlc);
    let remote = (rec.hlc.as_str(), rec.device_id.as_str());
    let (row, purge) = local_version(conn, spec.table, &rec.id)?;
    if let Some((hlc, device)) = row {
        return match remote.cmp(&(hlc.as_str(), device.as_str())) {
            Ordering::Greater => write_winner(conn, spec, rec, true, stats),
            Ordering::Equal => {
                conn.execute(
                    &format!(
                        "UPDATE {} SET dirty = 0 WHERE id = ?1 AND hlc = ?2",
                        spec.table
                    ),
                    params![rec.id, rec.hlc],
                )?;
                Ok(Outcome::Clean)
            }
            Ordering::Less => Ok(Outcome::Ignored),
        };
    }
    if let Some((hlc, device)) = purge {
        let device = if device.is_empty() {
            own_device.to_string()
        } else {
            device
        };
        return match remote.cmp(&(hlc.as_str(), device.as_str())) {
            Ordering::Greater => {
                let out = write_winner(conn, spec, rec, false, stats)?;
                if !matches!(out, Outcome::Parked | Outcome::Skipped) {
                    conn.execute(
                        "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2",
                        params![spec.table, rec.id],
                    )?;
                }
                Ok(out)
            }
            Ordering::Equal => {
                conn.execute(
                    "DELETE FROM sync_purged WHERE entity = ?1 AND id = ?2",
                    params![spec.table, rec.id],
                )?;
                Ok(Outcome::Clean)
            }
            Ordering::Less => Ok(Outcome::Ignored),
        };
    }
    if rec.data.is_none() {
        return Ok(Outcome::Ignored);
    }
    write_winner(conn, spec, rec, false, stats)
}

/// Whether a parked record would still replace what is stored here now.
fn still_wins(conn: &Connection, own_device: &str, rec: &SyncRecord) -> Result<bool> {
    let Some(spec) = codec::spec(&rec.entity) else {
        return Ok(false);
    };
    let remote = (rec.hlc.as_str(), rec.device_id.as_str());
    let (row, purge) = local_version(conn, spec.table, &rec.id)?;
    Ok(match (row, purge) {
        (Some((h, d)), _) => remote > (h.as_str(), d.as_str()),
        (None, Some((h, d))) => {
            let d = if d.is_empty() {
                own_device.to_string()
            } else {
                d
            };
            remote > (h.as_str(), d.as_str())
        }
        (None, None) => true,
    })
}

/// Applies the whole inbox in one transaction, stamping suppressed, sorted by entity dependency order then
/// `server_seq`, with foreign keys checked at commit. Records whose column or type is missing stay in the inbox;
/// everything else is removed from it.
pub(crate) fn apply_inbox(store: &mut Store) -> Result<ApplyStats> {
    let workspace_id = store.workspace_id().to_string();
    let own_device = state::device_id(store)?;
    let _quiet = store.sync_suppression().suppress();
    store.write(|tx| {
        tx.pragma_update(None, "defer_foreign_keys", true)?;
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
                    tracing::warn!(seq, "skipping a pulled record of an unknown entity or shape");
                    tx.execute("DELETE FROM sync_inbox WHERE server_seq = ?1", [seq])?;
                    stats.skipped += 1;
                }
            }
        }
        todo.sort_by_key(|(rank, seq, _)| (*rank, *seq));
        let mut parked: Vec<(i64, SyncRecord)> = Vec::new();
        for (_, seq, rec) in todo {
            let outcome = merge_one(tx, &workspace_id, &own_device, &rec, &mut stats)?;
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
                    tracing::warn!(entity = %rec.entity, id = %rec.id, "skipping a malformed pulled record");
                    stats.skipped += 1;
                }
                Outcome::Parked => {
                    parked.push((seq, rec));
                    continue;
                }
            }
            tx.execute("DELETE FROM sync_inbox WHERE server_seq = ?1", [seq])?;
        }
        // A parked version that a later record of the same row has since beaten is not needed any more.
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

/// Restores a column when none is left, then moves live tasks out of deleted or missing columns (ordinary, stamped
/// writes). Returns how many rows it changed (the restored column counts as one).
pub(crate) fn repair(store: &mut Store) -> Result<usize> {
    let ws = store.workspace_id().to_string();
    store.write(|tx| {
        let restored = crate::board::restore_a_column_if_none_left(tx, &ws)?;
        Ok(usize::from(restored) + crate::board::rehome_orphan_tasks(tx, &ws)?)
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
                     hlc = excluded.hlc, dirty = 1, version = 1, device_id = excluded.device_id
                 WHERE workspaces.hlc IN ('', ?3)",
                params![ws, now, zero, device],
            )?;
            let seeded =
                crate::board::seed_with_ids(tx, &ws, |table, name| seed_id(&ws, table, name))?;
            for (table, id) in seeded {
                tx.execute(
                    &format!(
                        "UPDATE {table} SET hlc = ?2, dirty = 1, version = 1, device_id = ?3 WHERE id = ?1"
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
