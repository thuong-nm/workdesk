//! Shared by the sync integration tests: an in-memory sync server that follows the push / pull rules of
//! `docs/sync-protocol.md`, and "devices" (an account database, the app's connection and a sync engine).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::types::Value as SqlValue;
use rusqlite::Connection;
use workdesk_core::sync::{
    BoxFuture, Hlc, PullResponse, PushAccepted, PushRejected, PushRequest, PushResponse,
    SyncEngine, SyncRecord, SyncTransport, TransportError, SYNCED_TABLES,
};
use workdesk_core::Store;

/// What the fake server holds and how it misbehaves.
#[derive(Debug, Default)]
pub struct ServerState {
    /// Latest version of every record, by (entity, id).
    pub records: BTreeMap<(String, String), SyncRecord>,
    pub seq: i64,
    /// Largest pull page the server returns (the protocol allows 500).
    pub page_limit: Option<usize>,
    /// Every call fails as if the server were unreachable.
    pub offline: bool,
    /// Every call fails with `SignedOut`.
    pub signed_out: bool,
    /// Every call fails with this error.
    pub fail_with: Option<TransportError>,
    /// Every answer arrives after this long.
    pub delay: Duration,
    /// Pushes fail as if the server were unreachable (pulls work).
    pub push_offline: bool,
    /// The next N pushes are stored, but their answer is lost (the client sees a timeout).
    pub lose_push_responses: u32,
    /// After this many more successful pulls, pulls fail (as if the connection dropped mid-sync).
    pub fail_pulls_after: Option<usize>,
    pub push_calls: usize,
    pub pull_calls: usize,
    /// The `since` of every pull.
    pub pull_log: Vec<i64>,
    /// Sizes of the accepted push batches.
    pub push_batches: Vec<usize>,
    /// Bytes of the JSON body of every push request that reached validation.
    pub push_bytes: Vec<usize>,
}

/// The server refuses request bodies over 5 MiB (`413 payload_too_large`).
pub const MAX_REQUEST_BYTES: usize = 5 * 1024 * 1024;

/// The sync server of one account (one workspace), in memory.
#[derive(Debug)]
pub struct FakeServer {
    pub workspace_id: String,
    state: Mutex<ServerState>,
}

fn validation(message: String) -> TransportError {
    TransportError::Server {
        status: 400,
        code: "validation".into(),
        message,
    }
}

impl FakeServer {
    pub fn new() -> Arc<FakeServer> {
        Arc::new(FakeServer {
            workspace_id: uuid::Uuid::now_v7().to_string(),
            state: Mutex::new(ServerState::default()),
        })
    }

    pub fn state(&self) -> MutexGuard<'_, ServerState> {
        self.state.lock().unwrap()
    }

    pub fn transport(self: &Arc<Self>) -> Arc<dyn SyncTransport> {
        self.clone()
    }

    pub fn seq(&self) -> i64 {
        self.state().seq
    }

    /// Push and pull calls so far.
    pub fn calls(&self) -> usize {
        let st = self.state();
        st.push_calls + st.pull_calls
    }

    pub fn record(&self, entity: &str, id: &str) -> Option<SyncRecord> {
        self.state()
            .records
            .get(&(entity.to_string(), id.to_string()))
            .cloned()
    }

    /// Live (not purged, not soft-deleted) records of an entity.
    pub fn live(&self, entity: &str) -> Vec<SyncRecord> {
        self.state()
            .records
            .values()
            .filter(|r| r.entity == entity && r.data.is_some() && !r.deleted)
            .cloned()
            .collect()
    }

    /// Stores a record as if another device had pushed it.
    pub fn inject(&self, rec: SyncRecord) -> i64 {
        let mut st = self.state();
        st.seq += 1;
        let seq = st.seq;
        let stored = SyncRecord {
            server_seq: Some(seq),
            updated_at: Some(1),
            ..rec
        };
        st.records
            .insert((stored.entity.clone(), stored.id.clone()), stored);
        seq
    }

    fn validate(&self, records: &[SyncRecord]) -> Result<(), TransportError> {
        // The body exactly as the client sends it.
        let bytes = serde_json::to_vec(&PushRequest {
            records: records.to_vec(),
        })
        .unwrap()
        .len();
        self.state().push_bytes.push(bytes);
        if bytes > MAX_REQUEST_BYTES {
            return Err(TransportError::Server {
                status: 413,
                code: "payload_too_large".into(),
                message: "The request is too large.".into(),
            });
        }
        if records.len() > 500 {
            return Err(validation("A push holds at most 500 records.".into()));
        }
        for (i, r) in records.iter().enumerate() {
            if !SYNCED_TABLES.contains(&r.entity.as_str()) {
                return Err(validation(format!("records[{i}].entity is unknown.")));
            }
            if r.workspace_id != self.workspace_id {
                return Err(validation(format!(
                    "records[{i}].workspace_id is not yours."
                )));
            }
            if r.entity == "workspaces" && r.id != self.workspace_id {
                return Err(validation(format!(
                    "records[{i}].id must be your workspace id."
                )));
            }
            if !Hlc::is_valid(&r.hlc) {
                return Err(validation(format!("records[{i}].hlc is not a valid HLC.")));
            }
            if r.id.is_empty() || r.id.len() > 64 || r.device_id.len() > 64 {
                return Err(validation(format!("records[{i}] has a bad id.")));
            }
            if r.data.as_ref().is_some_and(|d| !d.is_object()) {
                return Err(validation(format!(
                    "records[{i}].data must be an object or null."
                )));
            }
            if r.server_seq.is_some() || r.updated_at.is_some() {
                return Err(validation(format!("records[{i}] carries server fields.")));
            }
        }
        Ok(())
    }

    fn do_push(&self, records: &[SyncRecord]) -> Result<PushResponse, TransportError> {
        let mut st = self.state();
        st.push_calls += 1;
        if let Some(e) = st.fail_with.clone() {
            return Err(e);
        }
        if st.signed_out {
            return Err(TransportError::SignedOut);
        }
        if st.offline || st.push_offline {
            return Err(TransportError::Offline("connection refused".into()));
        }
        drop(st);
        self.validate(records)?;
        let mut st = self.state();
        let mut resp = PushResponse::default();
        for r in records {
            let key = (r.entity.clone(), r.id.clone());
            let stored = st.records.get(&key).cloned();
            let accept_new = match &stored {
                None => true,
                Some(s) => {
                    (r.hlc.as_str(), r.device_id.as_str()) > (s.hlc.as_str(), s.device_id.as_str())
                }
            };
            if accept_new {
                st.seq += 1;
                let seq = st.seq;
                st.records.insert(
                    key,
                    SyncRecord {
                        server_seq: Some(seq),
                        updated_at: Some(seq),
                        ..r.clone()
                    },
                );
                resp.accepted.push(PushAccepted {
                    entity: r.entity.clone(),
                    id: r.id.clone(),
                    server_seq: seq,
                });
                continue;
            }
            let s = stored.expect("stored");
            if (r.hlc.as_str(), r.device_id.as_str()) == (s.hlc.as_str(), s.device_id.as_str()) {
                resp.accepted.push(PushAccepted {
                    entity: r.entity.clone(),
                    id: r.id.clone(),
                    server_seq: s.server_seq.unwrap(),
                });
            } else {
                resp.rejected.push(PushRejected {
                    entity: r.entity.clone(),
                    id: r.id.clone(),
                    server_record: s,
                });
            }
        }
        st.push_batches.push(records.len());
        if st.lose_push_responses > 0 {
            st.lose_push_responses -= 1;
            return Err(TransportError::Offline("the request timed out".into()));
        }
        Ok(resp)
    }

    fn do_pull(&self, since: i64, limit: usize) -> Result<PullResponse, TransportError> {
        let mut st = self.state();
        st.pull_calls += 1;
        st.pull_log.push(since);
        if let Some(e) = st.fail_with.clone() {
            return Err(e);
        }
        if st.signed_out {
            return Err(TransportError::SignedOut);
        }
        if st.offline {
            return Err(TransportError::Offline("connection refused".into()));
        }
        if let Some(n) = st.fail_pulls_after {
            if n == 0 {
                return Err(TransportError::Offline("connection reset".into()));
            }
            st.fail_pulls_after = Some(n - 1);
        }
        let limit = limit.clamp(1, 500).min(st.page_limit.unwrap_or(500).max(1));
        let mut newer: Vec<&SyncRecord> = st
            .records
            .values()
            .filter(|r| r.server_seq.unwrap() > since)
            .collect();
        newer.sort_by_key(|r| r.server_seq);
        let has_more = newer.len() > limit;
        let records: Vec<SyncRecord> = newer.into_iter().take(limit).cloned().collect();
        let next_seq = records.last().map_or(since, |r| r.server_seq.unwrap());
        Ok(PullResponse {
            records,
            next_seq,
            has_more,
        })
    }
}

impl SyncTransport for FakeServer {
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
        let delay = self.state().delay;
        let out = self.do_push(records);
        Box::pin(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            out
        })
    }

    fn pull(
        &self,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'_, Result<PullResponse, TransportError>> {
        let delay = self.state().delay;
        let out = self.do_pull(since, limit);
        Box::pin(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            out
        })
    }
}

/// One signed-in device: its account database, the app's connection to it and a sync engine (its own
/// connection).
pub struct Device {
    pub dir: tempfile::TempDir,
    pub path: PathBuf,
    pub app: Store,
    pub engine: SyncEngine,
}

pub fn device(server: &Arc<FakeServer>) -> Device {
    device_with(server, 500)
}

pub fn device_with(server: &Arc<FakeServer>, page_size: usize) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts").join("user").join("workdesk.db");
    let app = Store::open_account(&path, &server.workspace_id).unwrap();
    let engine = SyncEngine::new(&path, &server.workspace_id, server.transport())
        .unwrap()
        .with_local_db(dir.path().join("workdesk.db"))
        .with_page_size(page_size);
    Device {
        dir,
        path,
        app,
        engine,
    }
}

impl Device {
    pub fn peek(&self) -> Connection {
        Connection::open(&self.path).unwrap()
    }

    /// Every row of a table (all columns, sync columns included), ordered by id.
    pub fn rows(&self, table: &str) -> Vec<Vec<SqlValue>> {
        rows(&self.peek(), table)
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.peek().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    pub fn inbox(&self) -> i64 {
        self.count("SELECT count(*) FROM sync_inbox")
    }

    pub fn state(&self, key: &str) -> Option<String> {
        use rusqlite::OptionalExtension;
        self.peek()
            .query_row("SELECT value FROM sync_state WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .unwrap()
    }

    pub async fn sync(&self) -> workdesk_core::sync::SyncReport {
        self.engine.sync_once().await.unwrap()
    }
}

pub fn rows(conn: &Connection, table: &str) -> Vec<Vec<SqlValue>> {
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2"))
        .unwrap();
    let n = stmt.column_count();
    let rows = stmt
        .query_map([], |r| {
            (0..n)
                .map(|i| r.get::<_, SqlValue>(i))
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap();
    rows.collect::<rusqlite::Result<_>>().unwrap()
}

/// Asserts that two devices hold exactly the same synced data (every column of every synced table, sync
/// columns included, and the assignees).
pub fn assert_same_data(a: &Device, b: &Device) {
    for table in SYNCED_TABLES.iter().chain(["board_task_assignees"].iter()) {
        assert_eq!(a.rows(table), b.rows(table), "{table} differs");
    }
}

/// Waits (up to `timeout`) until `f` is true.
pub async fn wait_until(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let end = tokio::time::Instant::now() + timeout;
    loop {
        if f() {
            return true;
        }
        if tokio::time::Instant::now() >= end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub fn local_db(dir: &Path) -> PathBuf {
    dir.join("workdesk.db")
}
