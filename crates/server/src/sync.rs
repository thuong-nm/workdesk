//! `/v1/sync/*` — push (last writer wins by `(hlc, device_id)`, `data` merged key by key) and pull (by
//! `server_seq`).
//!
//! Records are stored under the user id of the access token (primary key `(user_id, entity, id)`); no query of this
//! module takes a user or workspace id from the request.
//!
//! Each entity carries the protocol version that introduced it ([`ENTITIES`]). A request in an older version
//! ([`ClientProtocol`]) may not push such an entity (`400 validation`, like an unknown one) and never pulls its
//! records: the pull query only selects the entities that version knows, so `limit`, `has_more` and `next_seq` count
//! only those.

use std::collections::HashMap;

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::postgres::PgRow;
use sqlx::Row;

use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery, AuthUser};
use crate::protocol::ClientProtocol;
use crate::state::AppState;

/// A synced entity: the client's table name and the protocol version that introduced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entity {
    pub name: &'static str,
    /// The first protocol version that knows this entity. A request in an older version may not push its records
    /// and never pulls them.
    pub since: u32,
}

/// Entity allow-list, in dependency order (a record may only reference records of entities listed before it).
pub const ENTITIES: [Entity; 6] = [
    Entity {
        name: "workspaces",
        since: 1,
    },
    Entity {
        name: "people",
        since: 1,
    },
    Entity {
        name: "board_columns",
        since: 1,
    },
    Entity {
        name: "board_task_types",
        since: 1,
    },
    Entity {
        name: "board_tasks",
        since: 1,
    },
    Entity {
        name: "notes",
        since: 2,
    },
];

/// Whether a request in protocol `version` may push and pull `entity`: it is allow-listed and not newer than
/// `version`.
pub fn entity_known(entity: &str, version: u32) -> bool {
    ENTITIES
        .iter()
        .any(|e| e.name == entity && e.since <= version)
}

/// The entities a request in protocol `version` knows, in dependency order (the pull filter).
pub fn known_entities(version: u32) -> Vec<&'static str> {
    ENTITIES
        .iter()
        .filter(|e| e.since <= version)
        .map(|e| e.name)
        .collect()
}

/// The entity whose single record's `id` is the account's `workspace_id`.
pub const WORKSPACES: &str = "workspaces";
/// Maximum records per push.
pub const MAX_PUSH_RECORDS: usize = 500;
/// Default and maximum page size of a pull.
pub const MAX_PULL_LIMIT: i64 = 500;
/// Longest `id` / `device_id`, in characters.
pub const MAX_ID_CHARS: usize = 64;

/// `^\d{15}-\d{5}$` (ASCII digits only).
pub fn is_valid_hlc(hlc: &str) -> bool {
    let b = hlc.as_bytes();
    b.len() == 21
        && b[15] == b'-'
        && b[..15].iter().all(u8::is_ascii_digit)
        && b[16..].iter().all(u8::is_ascii_digit)
}

// ---------------------------------------------------------------------------------------------------------------
// Wire objects
// ---------------------------------------------------------------------------------------------------------------

/// A validated record as pushed by a client.
#[derive(Debug, Clone, PartialEq)]
pub struct PushRecord {
    pub entity: String,
    pub id: String,
    pub workspace_id: String,
    /// A JSON object, or `None` (`null`) for a purged record.
    pub data: Option<Value>,
    pub version: i64,
    pub hlc: String,
    pub deleted: bool,
    pub device_id: String,
}

/// `{"records": [Record]}`. Records stay raw JSON until [`validate`] so every error names its record and field.
#[derive(Debug, Deserialize)]
pub struct PushBody {
    pub records: Vec<Value>,
}

/// A record as returned by the server (pull, rejected push).
#[derive(Debug, Serialize)]
pub struct ServerRecord {
    pub entity: String,
    pub id: String,
    pub workspace_id: String,
    pub data: Option<Value>,
    pub version: i64,
    pub hlc: String,
    pub deleted: bool,
    pub device_id: String,
    pub server_seq: i64,
    /// When the server stored this version (milliseconds since the Unix epoch).
    pub updated_at: i64,
}

impl ServerRecord {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(ServerRecord {
            entity: row.try_get("entity")?,
            id: row.try_get("id")?,
            workspace_id: row.try_get("workspace_id")?,
            data: row.try_get("data")?,
            version: row.try_get("version")?,
            hlc: row.try_get("hlc")?,
            deleted: row.try_get("deleted")?,
            device_id: row.try_get("device_id")?,
            server_seq: row.try_get("server_seq")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct Accepted {
    pub entity: String,
    pub id: String,
    pub server_seq: i64,
}

#[derive(Debug, Serialize)]
pub struct Rejected {
    pub entity: String,
    pub id: String,
    pub server_record: ServerRecord,
}

#[derive(Debug, Serialize)]
pub struct PushResponse {
    pub accepted: Vec<Accepted>,
    pub rejected: Vec<Rejected>,
}

#[derive(Debug, Serialize)]
pub struct PullResponse {
    pub records: Vec<ServerRecord>,
    pub next_seq: i64,
    pub has_more: bool,
}

// ---------------------------------------------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------------------------------------------

/// JSONB cannot hold U+0000: NUL characters left in `data` strings (and keys) become U+FFFD.
pub fn replace_nul(v: &mut Value) {
    match v {
        Value::String(s) if s.contains('\0') => *s = s.replace('\0', "\u{FFFD}"),
        Value::Array(items) => items.iter_mut().for_each(replace_nul),
        Value::Object(map) => {
            if map.keys().any(|k| k.contains('\0')) {
                let entries: Vec<(String, Value)> = std::mem::take(map).into_iter().collect();
                for (k, mut val) in entries {
                    replace_nul(&mut val);
                    map.insert(k.replace('\0', "\u{FFFD}"), val);
                }
            } else {
                map.values_mut().for_each(replace_nul);
            }
        }
        _ => {}
    }
}

/// Validates a whole push in protocol `version` for the account whose workspace id is `workspace_id`. The first
/// invalid record rejects the request: `400 validation` naming that record's first invalid field (e.g.
/// `records[3].hlc`). An entity newer than `version` is invalid exactly like an unknown one.
pub fn validate(
    records: Vec<Value>,
    workspace_id: &str,
    version: u32,
) -> Result<Vec<PushRecord>, ApiError> {
    if records.len() > MAX_PUSH_RECORDS {
        return Err(ApiError::field(
            "records",
            format!("A push holds at most {MAX_PUSH_RECORDS} records."),
        ));
    }
    records
        .into_iter()
        .enumerate()
        .map(|(i, record)| {
            parse_record(record, workspace_id, version)
                .map_err(|(field, problem)| invalid_field(i, field, problem))
        })
        .collect()
}

fn invalid_field(i: usize, field: &str, problem: &str) -> ApiError {
    let name = if field.is_empty() {
        format!("records[{i}]")
    } else {
        format!("records[{i}].{field}")
    };
    let message = format!("{name} {problem}");
    ApiError::field(name, message)
}

type FieldError = (&'static str, &'static str);

fn string_field<'a>(
    map: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, FieldError> {
    let s = map
        .get(field)
        .and_then(Value::as_str)
        .ok_or((field, "must be a string."))?;
    if s.contains('\0') {
        return Err((field, "must not contain NUL characters."));
    }
    Ok(s)
}

fn id_field<'a>(map: &'a Map<String, Value>, field: &'static str) -> Result<&'a str, FieldError> {
    let s = string_field(map, field)?;
    if s.is_empty() || s.chars().count() > MAX_ID_CHARS {
        return Err((
            field,
            "must be a non-empty string of at most 64 characters.",
        ));
    }
    Ok(s)
}

fn parse_record(record: Value, workspace_id: &str, version: u32) -> Result<PushRecord, FieldError> {
    let Value::Object(mut map) = record else {
        return Err(("", "must be a JSON object."));
    };
    let entity = string_field(&map, "entity")?;
    if !entity_known(entity, version) {
        return Err(("entity", "is not a known entity."));
    }
    let id = id_field(&map, "id")?;
    if string_field(&map, "workspace_id")? != workspace_id {
        return Err(("workspace_id", "must be this account's workspace_id."));
    }
    if entity == WORKSPACES && id != workspace_id {
        return Err((
            "id",
            "of a workspaces record must be this account's workspace_id.",
        ));
    }
    if !matches!(map.get("data"), Some(Value::Object(_) | Value::Null)) {
        return Err(("data", "must be a JSON object or null."));
    }
    let version = map
        .get("version")
        .and_then(Value::as_i64)
        .filter(|v| *v >= 0)
        .ok_or(("version", "must be an integer ≥ 0."))?;
    let hlc = string_field(&map, "hlc")?;
    if !is_valid_hlc(hlc) {
        return Err(("hlc", "is not a valid HLC."));
    }
    let deleted = map
        .get("deleted")
        .and_then(Value::as_bool)
        .ok_or(("deleted", "must be true or false."))?;
    let device_id = id_field(&map, "device_id")?;

    let (entity, id, workspace_id, hlc, device_id) = (
        entity.to_string(),
        id.to_string(),
        workspace_id.to_string(),
        hlc.to_string(),
        device_id.to_string(),
    );
    let data = match map.remove("data") {
        Some(Value::Null) | None => None,
        Some(mut object) => {
            replace_nul(&mut object);
            Some(object)
        }
    };
    Ok(PushRecord {
        entity,
        id,
        workspace_id,
        data,
        version,
        hlc,
        deleted,
        device_id,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------------------------------------------

/// Insert, or replace when the incoming `(hlc, device_id)` is strictly greater (byte-wise: "C" collation). Returns
/// a row only when the change was applied. `nextval` runs for every statement, so ignored versions leave gaps in
/// the (global) sequence; the numbers a user sees still strictly increase.
///
/// `data` is merged key by key (top level): the pushed keys win, a stored key the push lacks is kept. A client one
/// protocol version older does not know fields added since and leaves them out; replacing `data` wholesale would
/// erase them on every device. A purge (`data: null`) replaces, and so does the first version after a purge.
const UPSERT_SQL: &str = "\
INSERT INTO records (user_id, entity, id, workspace_id, data, version, hlc, deleted, device_id, server_seq, updated_at)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, nextval('records_server_seq'), $10)
ON CONFLICT (user_id, entity, id) DO UPDATE SET
    workspace_id = EXCLUDED.workspace_id,
    data = CASE WHEN EXCLUDED.data IS NULL OR records.data IS NULL THEN EXCLUDED.data
                ELSE records.data || EXCLUDED.data END,
    version = EXCLUDED.version,
    hlc = EXCLUDED.hlc,
    deleted = EXCLUDED.deleted,
    device_id = EXCLUDED.device_id,
    server_seq = EXCLUDED.server_seq,
    updated_at = EXCLUDED.updated_at
WHERE (records.hlc, records.device_id) < (EXCLUDED.hlc, EXCLUDED.device_id)
RETURNING server_seq";

const SELECT_ONE_SQL: &str = "\
SELECT entity, id, workspace_id, data, version, hlc, deleted, device_id, server_seq, updated_at
FROM records WHERE user_id = $1 AND entity = $2 AND id = $3";

/// Only the entities the request's protocol version knows (`$4`), so the `LIMIT` (and with it `has_more` and
/// `next_seq`) counts only records that version may see.
/// Most `data` bytes (as JSON text) a pull page carries before it stops early. A note body can be about 1 MiB, so a
/// page of `limit` records could otherwise reach hundreds of MiB. A page always holds at least one record.
pub const PULL_PAGE_BYTES: i64 = 4 * 1024 * 1024;

/// The next page: up to `$3` records (`limit + 1`, to know whether more follow) of the entities `$4`, cut where the
/// running total of `data` sizes passes `$5` (the first record always stays). `page_rows` is how many records the
/// uncut page had, so `has_more` also covers a page cut by size.
const PULL_SQL: &str = "\
SELECT entity, id, workspace_id, data, version, hlc, deleted, device_id, server_seq, updated_at, page_rows
FROM (
    SELECT page.*,
           sum(size) OVER (ORDER BY server_seq ROWS UNBOUNDED PRECEDING) AS upto,
           row_number() OVER (ORDER BY server_seq) AS rn,
           count(*) OVER () AS page_rows
    FROM (
        SELECT entity, id, workspace_id, data, version, hlc, deleted, device_id, server_seq, updated_at,
               coalesce(octet_length(data::text), 0)::bigint AS size
        FROM records WHERE user_id = $1 AND server_seq > $2 AND entity = ANY($4)
        ORDER BY server_seq ASC LIMIT $3
    ) page
) sized
WHERE rn = 1 OR upto <= $5
ORDER BY server_seq ASC";

/// `POST /v1/sync/push {"records": [Record]}` → `{"accepted": [...], "rejected": [...]}`.
pub async fn push(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
    ApiJson(body): ApiJson<PushBody>,
) -> Result<Json<PushResponse>, ApiError> {
    let records = validate(body.records, &auth.workspace_id.to_string(), version)?;
    let mut response = PushResponse {
        accepted: Vec::with_capacity(records.len()),
        rejected: Vec::new(),
    };
    if records.is_empty() {
        return Ok(Json(response));
    }

    let now_ms = chrono::Utc::now().timestamp_millis();
    let mut tx = state.pool.begin().await?;
    // Serialize this user's pushes: sequence numbers are drawn while the user's row is locked and become visible at
    // commit, in order, so a concurrent pull can never skip one.
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(auth.user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::Unauthorized)?;

    for rec in records {
        let applied: Option<i64> = sqlx::query_scalar(UPSERT_SQL)
            .bind(auth.user_id)
            .bind(&rec.entity)
            .bind(&rec.id)
            .bind(&rec.workspace_id)
            .bind(&rec.data)
            .bind(rec.version)
            .bind(&rec.hlc)
            .bind(rec.deleted)
            .bind(&rec.device_id)
            .bind(now_ms)
            .fetch_optional(&mut *tx)
            .await?;
        if let Some(server_seq) = applied {
            response.accepted.push(Accepted {
                entity: rec.entity,
                id: rec.id,
                server_seq,
            });
            continue;
        }
        // Not applied: an idempotent retry (same pair) or an older version. The stored record has the pushed entity,
        // which `validate` checked against this request's version, so it needs no version filter.
        let row = sqlx::query(SELECT_ONE_SQL)
            .bind(auth.user_id)
            .bind(&rec.entity)
            .bind(&rec.id)
            .fetch_one(&mut *tx)
            .await?;
        let stored = ServerRecord::from_row(&row)?;
        if stored.hlc == rec.hlc && stored.device_id == rec.device_id {
            response.accepted.push(Accepted {
                entity: rec.entity,
                id: rec.id,
                server_seq: stored.server_seq,
            });
        } else {
            response.rejected.push(Rejected {
                entity: rec.entity,
                id: rec.id,
                server_record: stored,
            });
        }
    }
    tx.commit().await?;
    tracing::debug!(
        user_id = %auth.user_id,
        accepted = response.accepted.len(),
        rejected = response.rejected.len(),
        "push"
    );
    Ok(Json(response))
}

/// `?since` (default 0, integer ≥ 0) and `?limit` (default and maximum [`MAX_PULL_LIMIT`], at least 1).
fn pull_params(params: &HashMap<String, String>) -> Result<(i64, i64), ApiError> {
    let since = match params.get("since") {
        None => 0,
        Some(v) => v
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= 0)
            .ok_or_else(|| ApiError::field("since", "since must be an integer ≥ 0."))?,
    };
    let limit = match params.get("limit") {
        None => MAX_PULL_LIMIT,
        Some(v) => v
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| (1..=MAX_PULL_LIMIT).contains(n))
            .ok_or_else(|| {
                ApiError::field(
                    "limit",
                    format!("limit must be an integer from 1 to {MAX_PULL_LIMIT}."),
                )
            })?,
    };
    Ok((since, limit))
}

/// `GET /v1/sync/pull?since=<seq>&limit=<n>` → the caller's records with `server_seq > since`, ascending, of the
/// entities the request's protocol version knows.
pub async fn pull(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
    ApiQuery(params): ApiQuery<HashMap<String, String>>,
) -> Result<Json<PullResponse>, ApiError> {
    let (since, limit) = pull_params(&params)?;
    let rows = sqlx::query(PULL_SQL)
        .bind(auth.user_id)
        .bind(since)
        .bind(limit + 1)
        .bind(known_entities(version))
        .bind(PULL_PAGE_BYTES)
        .fetch_all(&state.pool)
        .await?;
    let page_rows: i64 = match rows.first() {
        Some(row) => row.try_get("page_rows")?,
        None => 0,
    };
    let records = rows
        .iter()
        .take(limit as usize)
        .map(ServerRecord::from_row)
        .collect::<Result<Vec<_>, _>>()?;
    // More follow when the page had `limit + 1` records, or when it was cut by size before its end.
    let has_more = page_rows > records.len() as i64;
    let next_seq = records.last().map_or(since, |r| r.server_seq);
    Ok(Json(PullResponse {
        records,
        next_seq,
        has_more,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{MIN_PROTOCOL_VERSION, PROTOCOL_VERSION};
    use serde_json::json;

    const WS: &str = "0190a5d0-0000-4000-8000-000000000001";
    /// The current protocol version.
    const N: u32 = PROTOCOL_VERSION;

    fn rec() -> Value {
        json!({
            "entity": "board_tasks", "id": "t1", "workspace_id": WS, "data": { "title": "x" }, "version": 3,
            "hlc": "001731340800000-00000", "deleted": false, "device_id": "d1"
        })
    }

    fn with(patch: Value) -> Value {
        let mut r = rec();
        for (k, v) in patch.as_object().unwrap() {
            if v == &json!("<remove>") {
                r.as_object_mut().unwrap().remove(k);
            } else {
                r[k] = v.clone();
            }
        }
        r
    }

    fn error_field(records: Vec<Value>) -> String {
        error_field_in(records, N)
    }

    fn error_field_in(records: Vec<Value>, version: u32) -> String {
        match validate(records, WS, version) {
            Err(ApiError::Validation(fields)) => {
                assert_eq!(fields.len(), 1, "{fields:?}");
                fields.keys().next().unwrap().clone()
            }
            other => panic!("expected a validation error, got {other:?}"),
        }
    }

    #[test]
    fn hlc_format() {
        assert!(is_valid_hlc("001731340800000-00000"));
        assert!(is_valid_hlc("999999999999999-99999"));
        for bad in [
            "",
            "1731340800000-00000",
            "001731340800000-0000",
            "001731340800000_00000",
            "00173134080000a-00000",
            "001731340800000-00000 ",
            "٠01731340800000-00000",
        ] {
            assert!(!is_valid_hlc(bad), "{bad:?}");
        }
    }

    #[test]
    fn valid_records() {
        let records = validate(
            vec![rec(), with(json!({"data": null, "deleted": true}))],
            WS,
            N,
        )
        .unwrap();
        assert_eq!(records[0].data, Some(json!({ "title": "x" })));
        assert_eq!(records[1].data, None);
        // The workspace record itself, and NUL inside data (replaced).
        let ws = with(
            json!({"entity": "workspaces", "id": WS, "data": {"name": "a\u{0}b", "k\u{0}": 1}}),
        );
        let parsed = validate(vec![ws], WS, N).unwrap();
        assert_eq!(
            parsed[0].data,
            Some(json!({ "name": "a\u{FFFD}b", "k\u{FFFD}": 1 }))
        );
        assert!(validate(Vec::new(), WS, N).unwrap().is_empty());
    }

    #[test]
    fn each_invalid_field_is_named() {
        for (patch, field) in [
            (
                json!({"entity": "board_task_assignees"}),
                "records[1].entity",
            ),
            (json!({"entity": 5}), "records[1].entity"),
            (json!({"id": ""}), "records[1].id"),
            (json!({"id": "x".repeat(65)}), "records[1].id"),
            (json!({"id": "a\u{0}"}), "records[1].id"),
            (json!({"workspace_id": "other"}), "records[1].workspace_id"),
            (
                json!({"workspace_id": "<remove>"}),
                "records[1].workspace_id",
            ),
            (
                json!({"entity": "workspaces", "id": "not-the-workspace"}),
                "records[1].id",
            ),
            (json!({"data": [1]}), "records[1].data"),
            (json!({"data": "<remove>"}), "records[1].data"),
            (json!({"version": -1}), "records[1].version"),
            (json!({"version": 1.5}), "records[1].version"),
            (json!({"hlc": "1731340800000-00000"}), "records[1].hlc"),
            (json!({"deleted": "no"}), "records[1].deleted"),
            (json!({"device_id": ""}), "records[1].device_id"),
            (json!({"device_id": "d".repeat(65)}), "records[1].device_id"),
            (json!({"device_id": "d\u{0}"}), "records[1].device_id"),
        ] {
            assert_eq!(
                error_field(vec![rec(), with(patch.clone())]),
                field,
                "{patch}"
            );
        }
        assert_eq!(error_field(vec![rec(), json!(5)]), "records[1]");
        // The first invalid record decides, even when a later one is invalid too.
        assert_eq!(
            error_field(vec![
                with(json!({"hlc": "x"})),
                with(json!({"entity": "x"}))
            ]),
            "records[0].hlc"
        );
        assert_eq!(error_field(vec![rec(); MAX_PUSH_RECORDS + 1]), "records");
        assert!(validate(vec![rec(); MAX_PUSH_RECORDS], WS, N).is_ok());
        // 64 characters (not bytes) is fine.
        assert!(validate(vec![with(json!({"id": "é".repeat(64)}))], WS, N).is_ok());
    }

    #[test]
    fn entities_carry_the_version_that_introduced_them() {
        let names: Vec<&str> = ENTITIES.iter().map(|e| e.name).collect();
        assert_eq!(
            names,
            [
                "workspaces",
                "people",
                "board_columns",
                "board_task_types",
                "board_tasks",
                "notes"
            ]
        );
        // Every entity is known to the current version; versions never decrease along the dependency order.
        assert!(ENTITIES.iter().all(|e| (1..=N).contains(&e.since)));
        assert!(ENTITIES.windows(2).all(|w| w[0].since <= w[1].since));
        assert_eq!(
            known_entities(1),
            [
                "workspaces",
                "people",
                "board_columns",
                "board_task_types",
                "board_tasks"
            ]
        );
        assert_eq!(known_entities(2), names);
        assert_eq!(known_entities(MIN_PROTOCOL_VERSION).len(), 5);
        assert!(entity_known("notes", 2));
        assert!(!entity_known("notes", 1));
        assert!(entity_known("board_tasks", 1));
        assert!(!entity_known("board_task_assignees", 2));
    }

    #[test]
    fn notes_are_refused_in_version_1_like_an_unknown_entity() {
        let note = with(json!({
            "entity": "notes", "id": "n1",
            "data": { "title": "T", "body": "# Hi", "pinned": 0, "created_at": 1, "updated_at": 1 }
        }));
        let parsed = validate(vec![rec(), note.clone()], WS, 2).unwrap();
        assert_eq!(parsed[1].entity, "notes");
        assert_eq!(
            error_field_in(vec![rec(), note.clone()], 1),
            "records[1].entity"
        );
        let unknown = error_field_in(vec![rec(), with(json!({"entity": "nope"}))], 1);
        assert_eq!(unknown, "records[1].entity");
        // The same message as an unknown entity.
        match (
            validate(vec![note], WS, 1),
            validate(vec![with(json!({"entity": "nope"}))], WS, 1),
        ) {
            (Err(a), Err(b)) => {
                assert_eq!(a.message(), b.message());
                assert_eq!(a.message(), "records[0].entity is not a known entity.");
            }
            other => panic!("expected two validation errors, got {other:?}"),
        }
    }

    #[test]
    fn hlc_message_matches_the_contract_example() {
        match validate(
            vec![rec(), rec(), rec(), with(json!({"hlc": "bad"}))],
            WS,
            N,
        ) {
            Err(err) => assert_eq!(err.message(), "records[3].hlc is not a valid HLC."),
            Ok(_) => panic!("expected an error"),
        }
    }

    #[test]
    fn pull_parameters() {
        let p = |pairs: &[(&str, &str)]| {
            pull_params(
                &pairs
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            )
        };
        assert_eq!(p(&[]).unwrap(), (0, 500));
        assert_eq!(p(&[("since", "42"), ("limit", "1")]).unwrap(), (42, 1));
        for bad in [
            [("since", "-1")],
            [("since", "abc")],
            [("limit", "0")],
            [("limit", "501")],
            [("limit", "x")],
        ] {
            assert!(p(&bad).is_err(), "{bad:?}");
        }
    }
}
