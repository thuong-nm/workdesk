//! `/v1/sync/*` — push (every record merged field by field, see [`crate::merge`]) and pull (by `server_seq`), for
//! the personal workspace and the projects the caller is a member of.
//!
//! Personal records are stored under the user id of the access token (primary key `(user_id, entity, id)`); project
//! records under their project (primary key `(project_id, entity, id)`). A record reaches a project only when the
//! caller is a member of it at that moment ([`crate::projects`]); no query of this module takes a user id from the
//! request.
//!
//! Each entity carries the protocol version that introduced it ([`ENTITIES`]). A request in an older version
//! ([`ClientProtocol`]) may not push such an entity (`400 validation`, like an unknown one) and never pulls its
//! records: the pull query only selects the entities that version knows, so `limit`, `has_more` and `next_seq` count
//! only those. A version-2 request reaches the personal workspace only, never sends or receives field stamps, and
//! gets `accepted` / `rejected` answers only (docs/sync-protocol.md → Version-2 requests).
//!
//! A project's developer (version 4, DECISIONS D100) pulls the tasks assigned to its member person, their updates and
//! field values, and everything else of the board; any other record reaches it as a `hidden` record (no data), so a
//! copy it holds goes away. Its pushes may only change those tasks (never delete them) and create tasks assigned to
//! it; anything else is `rejected` or `refused` ([`developer_may_write`]). A version-3 request of a developer gets
//! `426`.
//!
//! Some keys are the server's to decide, whoever pushes (no protocol bump: new keys and outcomes every version
//! already handles): a task's `number` ([`crate::numbers`]), and in a project a task's `assignees`, which keep only
//! the project's live people, while a person the server does not hold is refused ([`crate::projects`]). A change the
//! server makes carries a server stamp ([`Version::server_set`]), so the push is answered `merged` (version 2:
//! `rejected`) and the client takes the server's value.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery, AuthUser};
use crate::merge::{is_valid_field_stamp, merge, stamp, won_everything, Fields, Version, DELETED};
use crate::notifications::{self, Assignments};
use crate::numbers;
use crate::projects::{self, Role};
use crate::protocol::{ClientProtocol, DRAWINGS_SINCE, FIELDS_SINCE, PROJECTS_SINCE, ROLES_SINCE};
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
pub const ENTITIES: [Entity; 11] = [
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
    // A task's timeline entries (each its own record, so two members adding one at once both keep theirs).
    Entity {
        name: "board_task_updates",
        since: 3,
    },
    // A board's custom task fields, then each task's value of one (its own record, so two fields filled in at once
    // are both kept).
    Entity {
        name: "board_fields",
        since: 3,
    },
    Entity {
        name: "board_field_values",
        since: 3,
    },
    // A drawing, then its elements (each its own record, so two devices drawing on one drawing keep both sides).
    Entity {
        name: "drawings",
        since: DRAWINGS_SINCE,
    },
    Entity {
        name: "drawing_elements",
        since: DRAWINGS_SINCE,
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

/// The entity whose single record per workspace has the workspace's id as its `id`.
pub const WORKSPACES: &str = "workspaces";
/// The entity that belongs to the personal workspace only (notes).
pub const NOTES: &str = "notes";
/// The entities that belong to the personal workspace only.
pub const PERSONAL_ONLY: [&str; 3] = [NOTES, "drawings", "drawing_elements"];
/// Maximum records per push.
pub const MAX_PUSH_RECORDS: usize = 500;
/// Default and maximum page size of a pull.
pub const MAX_PULL_LIMIT: i64 = 500;
/// Longest `id` / `workspace_id` / `device_id`, in characters.
pub const MAX_ID_CHARS: usize = 64;
/// `reason` of a refused record: its workspace is neither the caller's nor a project the caller is a member of.
pub const NOT_MEMBER: &str = "not_member";
/// `reason` of a refused record (version 4): a developer may not write it, and the server has no version of it; the
/// client removes the row it made.
pub const FORBIDDEN: &str = "forbidden";
/// `reason` of a refused record (version 4): the record belongs to a task the developer can't see; the client removes
/// its copy.
pub const NOT_VISIBLE: &str = "not_visible";
/// Tasks: what a developer sees depends on their `assignees`; the server numbers them ([`crate::numbers`]).
pub const BOARD_TASKS: &str = "board_tasks";
/// A task's `data` key holding its people's ids, in order.
pub const ASSIGNEES: &str = "assignees";
/// People: in a project, only the server adds them (its members' people, [`crate::projects`]).
pub const PEOPLE: &str = "people";
/// The entities that belong to one task (`data.task_id`), visible with it.
pub const TASK_CHILDREN: [&str; 2] = ["board_task_updates", "board_field_values"];

/// `^\d{15}-\d{5}$` (ASCII digits only).
pub fn is_valid_hlc(hlc: &str) -> bool {
    let b = hlc.as_bytes();
    b.len() == 21
        && b[15] == b'-'
        && b[..15].iter().all(u8::is_ascii_digit)
        && b[16..].iter().all(u8::is_ascii_digit)
}

/// A workspace id that names a project: a UUID in its canonical form (lowercase, with hyphens), as clients create
/// them and as the server writes workspace ids.
pub fn parse_workspace_id(s: &str) -> Option<Uuid> {
    let id = Uuid::parse_str(s).ok()?;
    (id.hyphenated().to_string() == s).then_some(id)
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
    pub data: Option<Map<String, Value>>,
    /// The field stamps the record names (version 3); `None` when it has none (every version-2 record).
    pub fields: Option<Fields>,
    pub version: i64,
    pub hlc: String,
    pub deleted: bool,
    pub device_id: String,
}

impl PushRecord {
    /// The pushed version with its field stamps written out.
    fn to_version(&self) -> Version {
        Version {
            data: self.data.clone(),
            fields: self.fields.clone().unwrap_or_default(),
            deleted: self.deleted,
            version: self.version,
            hlc: self.hlc.clone(),
            device_id: self.device_id.clone(),
        }
        .complete()
    }
}

/// `{"records": [Record]}`. Records stay raw JSON until [`validate`] so every error names its record and field.
#[derive(Debug, Deserialize)]
pub struct PushBody {
    pub records: Vec<Value>,
}

/// A record as returned by the server (pull, merged, rejected).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ServerRecord {
    pub entity: String,
    pub id: String,
    pub workspace_id: String,
    pub data: Option<Value>,
    /// Complete field stamps, for version-3 requests only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Fields>,
    pub version: i64,
    pub hlc: String,
    pub deleted: bool,
    pub device_id: String,
    pub server_seq: i64,
    /// When the server stored this version (milliseconds since the Unix epoch).
    pub updated_at: i64,
    /// Version 4, a developer's pull: a record it may not see (`data` is `null`, no `fields`): the client removes its
    /// copy, if any, without pushing anything.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

#[derive(Debug, Serialize)]
pub struct Accepted {
    pub entity: String,
    pub id: String,
    pub server_seq: i64,
}

/// A `merged` or `rejected` answer: the stored result.
#[derive(Debug, Serialize)]
pub struct WithServerRecord {
    pub entity: String,
    pub id: String,
    pub server_record: ServerRecord,
}

#[derive(Debug, Serialize)]
pub struct Refused {
    pub entity: String,
    pub id: String,
    pub workspace_id: String,
    pub reason: &'static str,
}

/// Version 3: all four lists. Version 2: `accepted` and `rejected` only.
#[derive(Debug, Serialize)]
pub struct PushResponse {
    pub accepted: Vec<Accepted>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged: Option<Vec<WithServerRecord>>,
    pub rejected: Vec<WithServerRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<Vec<Refused>>,
}

impl PushResponse {
    fn new(version: u32, capacity: usize) -> Self {
        let v3 = version >= FIELDS_SINCE;
        PushResponse {
            accepted: Vec::with_capacity(capacity),
            merged: v3.then(Vec::new),
            rejected: Vec::new(),
            refused: (version >= PROJECTS_SINCE).then(Vec::new),
        }
    }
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

/// Validates a whole push in protocol `version` for the account whose personal workspace id is `personal`. The
/// first invalid record rejects the request: `400 validation` naming that record's first invalid field (e.g.
/// `records[3].hlc`, `records[0].fields.title`). An entity newer than `version` is invalid exactly like an unknown
/// one. Whether the caller may write a project's records is decided later, per record (`refused`), not here.
pub fn validate(
    records: Vec<Value>,
    personal: &str,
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
            parse_record(record, personal, version)
                .map_err(|(field, problem)| invalid_field(i, &field, problem))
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

/// The field (relative to the record) and a sentence fragment about it.
type FieldError = (Cow<'static, str>, &'static str);

fn err(field: &'static str, problem: &'static str) -> FieldError {
    (Cow::Borrowed(field), problem)
}

fn string_field<'a>(
    map: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, FieldError> {
    let s = map
        .get(field)
        .and_then(Value::as_str)
        .ok_or(err(field, "must be a string."))?;
    if s.contains('\0') {
        return Err(err(field, "must not contain NUL characters."));
    }
    Ok(s)
}

fn id_field<'a>(map: &'a Map<String, Value>, field: &'static str) -> Result<&'a str, FieldError> {
    let s = string_field(map, field)?;
    if s.is_empty() || s.chars().count() > MAX_ID_CHARS {
        return Err(err(
            field,
            "must be a non-empty string of at most 64 characters.",
        ));
    }
    Ok(s)
}

fn parse_record(record: Value, personal: &str, version: u32) -> Result<PushRecord, FieldError> {
    let Value::Object(mut map) = record else {
        return Err(err("", "must be a JSON object."));
    };
    let projects = version >= PROJECTS_SINCE;
    let entity = string_field(&map, "entity")?;
    if !entity_known(entity, version) {
        return Err(err("entity", "is not a known entity."));
    }
    let id = id_field(&map, "id")?;
    let workspace_id = if projects {
        id_field(&map, "workspace_id")?
    } else {
        let workspace_id = string_field(&map, "workspace_id")?;
        if workspace_id != personal {
            return Err(err("workspace_id", "must be this account's workspace_id."));
        }
        workspace_id
    };
    if entity == WORKSPACES && id != workspace_id {
        return Err(err(
            "id",
            if projects {
                "of a workspaces record must be its workspace_id."
            } else {
                "of a workspaces record must be this account's workspace_id."
            },
        ));
    }
    if PERSONAL_ONLY.contains(&entity) && workspace_id != personal {
        return Err(err(
            "entity",
            match entity {
                NOTES => "is notes, which belongs to the personal workspace only.",
                "drawings" => "is drawings, which belongs to the personal workspace only.",
                _ => "is drawing_elements, which belongs to the personal workspace only.",
            },
        ));
    }
    if !matches!(map.get("data"), Some(Value::Object(_) | Value::Null)) {
        return Err(err("data", "must be a JSON object or null."));
    }
    let record_version = map
        .get("version")
        .and_then(Value::as_i64)
        .filter(|v| *v >= 0)
        .ok_or(err("version", "must be an integer ≥ 0."))?;
    let hlc = string_field(&map, "hlc")?;
    if !is_valid_hlc(hlc) {
        return Err(err("hlc", "is not a valid HLC."));
    }
    let deleted = map
        .get("deleted")
        .and_then(Value::as_bool)
        .ok_or(err("deleted", "must be true or false."))?;
    let device_id = id_field(&map, "device_id")?;

    let (entity, id, workspace_id, hlc, device_id) = (
        entity.to_string(),
        id.to_string(),
        workspace_id.to_string(),
        hlc.to_string(),
        device_id.to_string(),
    );
    let data = match map.remove("data") {
        Some(mut object) => {
            replace_nul(&mut object);
            match object {
                Value::Object(object) => Some(object),
                _ => None,
            }
        }
        None => None,
    };
    // Version 2 never sends field stamps; anything it sends under that name is ignored, as before.
    let fields = if version >= FIELDS_SINCE {
        parse_fields(
            map.remove("fields"),
            data.as_ref(),
            &stamp(&hlc, &device_id),
        )?
    } else {
        None
    };
    Ok(PushRecord {
        entity,
        id,
        workspace_id,
        data,
        fields,
        version: record_version,
        hlc,
        deleted,
        device_id,
    })
}

/// `fields` (absent or `null` = none): an object of field stamps, each valid, at most the record's stamp, and only
/// for keys of `data` or `deleted`.
fn parse_fields(
    raw: Option<Value>,
    data: Option<&Map<String, Value>>,
    record_stamp: &str,
) -> Result<Option<Fields>, FieldError> {
    const NOT_STAMPS: &str = "must be an object of field stamps.";
    let map = match raw {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(map)) => map,
        Some(_) => return Err(err("fields", NOT_STAMPS)),
    };
    let mut fields = Fields::new();
    for (key, value) in map {
        // Keys follow `data`'s, whose NUL characters became U+FFFD.
        let key = if key.contains('\0') {
            key.replace('\0', "\u{FFFD}")
        } else {
            key
        };
        let Value::String(field_stamp) = value else {
            return Err(err("fields", NOT_STAMPS));
        };
        let name = || Cow::Owned(format!("fields.{key}"));
        if !is_valid_field_stamp(&field_stamp) {
            return Err((name(), "is not a valid field stamp."));
        }
        if field_stamp.as_str() > record_stamp {
            return Err((name(), "is newer than the record's stamp."));
        }
        if key != DELETED && !data.is_some_and(|d| d.contains_key(&key)) {
            return Err((name(), "names a key that the record's data does not have."));
        }
        fields.insert(key, field_stamp);
    }
    Ok(Some(fields))
}

// ---------------------------------------------------------------------------------------------------------------
// Storage
// ---------------------------------------------------------------------------------------------------------------

/// Where records live: the caller's personal workspace (`records`, keyed by the user id) or a project
/// (`project_records`, keyed by the project id).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Stream {
    Personal(Uuid),
    Project(Uuid),
}

/// The statements of one table.
struct Statements {
    /// The stored versions of `($2[i], $3[i])` pairs.
    select: &'static str,
    /// The stored versions of every record of the entity `$2`.
    select_entity: &'static str,
    /// Stores a version with a new `server_seq`; returns it.
    upsert: &'static str,
    /// A pull page, see [`PULL_PAGE_BYTES`].
    pull: &'static str,
}

macro_rules! statements {
    ($table:literal, $key:literal) => {
        Statements {
            select: concat!(
                "SELECT entity, id, workspace_id, data, field_hlcs, field_hlcs_stamp, version, hlc, deleted, ",
                "device_id, server_seq, updated_at FROM ", $table, " WHERE ", $key, " = $1 ",
                "AND (entity, id) IN (SELECT e, i FROM unnest($2::text[], $3::text[]) AS t (e, i))"
            ),
            select_entity: concat!(
                "SELECT entity, id, workspace_id, data, field_hlcs, field_hlcs_stamp, version, hlc, deleted, ",
                "device_id, server_seq, updated_at FROM ", $table, " WHERE ", $key, " = $1 AND entity = $2"
            ),
            upsert: concat!(
                "INSERT INTO ", $table, " (", $key, ", entity, id, workspace_id, data, field_hlcs, field_hlcs_stamp, ",
                "version, hlc, deleted, device_id, server_seq, updated_at) ",
                "VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, nextval('records_server_seq'), $12) ",
                "ON CONFLICT (", $key, ", entity, id) DO UPDATE SET ",
                "workspace_id = EXCLUDED.workspace_id, data = EXCLUDED.data, field_hlcs = EXCLUDED.field_hlcs, ",
                "field_hlcs_stamp = EXCLUDED.field_hlcs_stamp, version = EXCLUDED.version, hlc = EXCLUDED.hlc, ",
                "deleted = EXCLUDED.deleted, device_id = EXCLUDED.device_id, server_seq = EXCLUDED.server_seq, ",
                "updated_at = EXCLUDED.updated_at ",
                "RETURNING server_seq"
            ),
            // The next page: up to `$3` records (`limit + 1`, to know whether more follow) of the entities `$4`, cut
            // where the running total of `data` sizes passes `$5` (the first record always stays). `page_rows` is
            // how many records the uncut page had, so `has_more` also covers a page cut by size. Only the entities
            // the request's version knows, so the `LIMIT` (and with it `has_more` and `next_seq`) counts only records
            // that version may see.
            pull: concat!(
                "SELECT entity, id, workspace_id, data, field_hlcs, field_hlcs_stamp, version, hlc, deleted, ",
                "device_id, server_seq, updated_at, page_rows FROM (",
                " SELECT page.*,",
                " sum(size) OVER (ORDER BY server_seq ROWS UNBOUNDED PRECEDING) AS upto,",
                " row_number() OVER (ORDER BY server_seq) AS rn,",
                " count(*) OVER () AS page_rows",
                " FROM (",
                "  SELECT entity, id, workspace_id, data, field_hlcs, field_hlcs_stamp, version, hlc, deleted,",
                "  device_id, server_seq, updated_at, coalesce(octet_length(data::text), 0)::bigint AS size",
                "  FROM ", $table, " WHERE ", $key, " = $1 AND server_seq > $2 AND entity = ANY($4)",
                "  ORDER BY server_seq ASC LIMIT $3",
                " ) page",
                ") sized WHERE rn = 1 OR upto <= $5 ORDER BY server_seq ASC"
            ),
        }
    };
}

const PERSONAL_STATEMENTS: Statements = statements!("records", "user_id");
const PROJECT_STATEMENTS: Statements = statements!("project_records", "project_id");

/// A developer's pull page of a project: like [`Statements::pull`], with `$6` the developer's member person. A task is
/// visible when its `assignees` hold `$6`; an update or field value when its task is; a purge record (no data) and
/// every other entity always. An invisible record comes without `data` and `field_hlcs`, with `hidden` set, and counts
/// nothing towards the page size.
const DEVELOPER_PULL: &str = concat!(
    "SELECT entity, id, workspace_id, data, field_hlcs, field_hlcs_stamp, version, hlc, deleted, ",
    "device_id, server_seq, updated_at, hidden, page_rows FROM (",
    " SELECT page.*,",
    " sum(size) OVER (ORDER BY server_seq ROWS UNBOUNDED PRECEDING) AS upto,",
    " row_number() OVER (ORDER BY server_seq) AS rn,",
    " count(*) OVER () AS page_rows",
    " FROM (",
    "  SELECT r.entity, r.id, r.workspace_id,",
    "  CASE WHEN v.visible THEN r.data END AS data,",
    "  CASE WHEN v.visible THEN r.field_hlcs END AS field_hlcs,",
    "  r.field_hlcs_stamp, r.version, r.hlc, r.deleted, r.device_id, r.server_seq, r.updated_at,",
    "  NOT v.visible AS hidden,",
    "  CASE WHEN v.visible THEN coalesce(octet_length(r.data::text), 0) ELSE 0 END::bigint AS size",
    "  FROM project_records r",
    "  CROSS JOIN LATERAL (SELECT CASE",
    "   WHEN r.data IS NULL THEN true",
    "   WHEN r.entity = 'board_tasks' THEN coalesce(r.data->'assignees', '[]'::jsonb) ? $6",
    "   WHEN r.entity IN ('board_task_updates', 'board_field_values') THEN EXISTS (",
    "    SELECT 1 FROM project_records t WHERE t.project_id = r.project_id AND t.entity = 'board_tasks'",
    "    AND t.id = r.data->>'task_id' AND t.data IS NOT NULL",
    "    AND coalesce(t.data->'assignees', '[]'::jsonb) ? $6)",
    "   ELSE true END AS visible) v",
    "  WHERE r.project_id = $1 AND r.server_seq > $2 AND r.entity = ANY($4)",
    "  ORDER BY r.server_seq ASC LIMIT $3",
    " ) page",
    ") sized WHERE rn = 1 OR upto <= $5 ORDER BY server_seq ASC"
);

/// Whether a task's `data` lists `person` among its `assignees`.
pub fn assigned_to(data: Option<&Map<String, Value>>, person: &str) -> bool {
    data.and_then(|d| d.get("assignees"))
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(person)))
}

/// A task child's `data.task_id`.
fn task_id_of(data: Option<&Map<String, Value>>) -> Option<&str> {
    data.and_then(|d| d.get("task_id")).and_then(Value::as_str)
}

/// What a developer's push may do with one record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeveloperCheck {
    /// Stored (merged) like anyone's.
    Allowed,
    /// Not allowed; the server has a version the developer may see, which it gets back as `rejected`.
    Rejected,
    /// Not allowed; `refused` with this reason ([`FORBIDDEN`], [`NOT_VISIBLE`]).
    Refused(&'static str),
}

/// The rules for a developer whose member person is `person` (docs/sync-protocol.md → Roles), given the stored
/// version of the record (`current`) and, for a task's update or field value, whether each task it names (the stored
/// version's and the pushed one's `task_id`) is visible to it (`tasks_visible`, `None` when it names none).
pub fn developer_may_write(
    rec: &PushRecord,
    current: Option<&Map<String, Value>>,
    has_current: bool,
    person: &str,
    tasks_visible: Option<bool>,
) -> DeveloperCheck {
    use DeveloperCheck::*;
    let entity = rec.entity.as_str();
    if entity == BOARD_TASKS {
        return match (has_current, current) {
            (true, stored) if !assigned_to(stored, person) => Refused(NOT_VISIBLE),
            (true, _) if rec.deleted || rec.data.is_none() => Rejected,
            (true, _) => Allowed,
            (false, _) if !rec.deleted && assigned_to(rec.data.as_ref(), person) => Allowed,
            (false, _) => Refused(FORBIDDEN),
        };
    }
    if TASK_CHILDREN.contains(&entity) {
        return match (tasks_visible, has_current) {
            (Some(true), _) => Allowed,
            (_, true) => Refused(NOT_VISIBLE),
            (_, false) => Refused(FORBIDDEN),
        };
    }
    // The board itself: columns, types, people, fields (and the project's own record, handled before).
    if has_current {
        Rejected
    } else {
        Refused(FORBIDDEN)
    }
}

/// Whether the task `task_id` of `stream` is assigned to `person`, loading its stored version into `stored` when the
/// push did not name it.
async fn task_visible(
    conn: &mut PgConnection,
    stored: &mut HashMap<RecordKey, Stored>,
    stream: Stream,
    task_id: &str,
    person: &str,
) -> Result<bool, sqlx::Error> {
    let key: RecordKey = (stream, BOARD_TASKS.to_string(), task_id.to_string());
    if !stored.contains_key(&key) {
        let mut wanted = HashMap::new();
        wanted.insert(stream, vec![(BOARD_TASKS.to_string(), task_id.to_string())]);
        stored.extend(load_stored(conn, &wanted).await?);
    }
    Ok(stored
        .get(&key)
        .is_some_and(|t| assigned_to(t.version.data.as_ref(), person)))
}

/// After a task's `assignees` changed: its updates and field values get new sequence numbers, so a developer who now
/// sees the task pulls them (one who no longer does gets them as hidden records).
pub(crate) async fn resequence_children(
    conn: &mut PgConnection,
    project_id: Uuid,
    task_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE project_records SET server_seq = nextval('records_server_seq') \
         WHERE project_id = $1 AND entity IN ('board_task_updates', 'board_field_values') \
         AND data->>'task_id' = $2",
    )
    .bind(project_id)
    .bind(task_id)
    .execute(conn)
    .await?;
    Ok(())
}

impl Stream {
    /// The user id of a personal stream, the project id of a project.
    pub(crate) fn key(self) -> Uuid {
        match self {
            Stream::Personal(user_id) => user_id,
            Stream::Project(project_id) => project_id,
        }
    }

    fn statements(self) -> &'static Statements {
        match self {
            Stream::Personal(_) => &PERSONAL_STATEMENTS,
            Stream::Project(_) => &PROJECT_STATEMENTS,
        }
    }
}

/// Most `data` bytes (as JSON text) a pull page carries before it stops early. A note body can be about 1 MiB, so a
/// page of `limit` records could otherwise reach hundreds of MiB. A page always holds at least one record.
pub const PULL_PAGE_BYTES: i64 = 4 * 1024 * 1024;

/// A stored record, its field stamps complete.
#[derive(Debug, Clone)]
pub(crate) struct Stored {
    pub(crate) entity: String,
    pub(crate) id: String,
    pub(crate) workspace_id: String,
    pub(crate) version: Version,
    pub(crate) server_seq: i64,
    pub(crate) updated_at: i64,
}

impl Stored {
    /// Field stamps are taken from `field_hlcs` only when they were written for the row's current stamp
    /// (`field_hlcs_stamp`): a row stored before field stamps existed, or written since by a binary that does not
    /// know them (a rollback), has every field at its record stamp.
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        let data: Option<Value> = row.try_get("data")?;
        let mut version = Version {
            data: match data {
                Some(Value::Object(map)) => Some(map),
                _ => None,
            },
            fields: Fields::new(),
            deleted: row.try_get("deleted")?,
            version: row.try_get("version")?,
            hlc: row.try_get("hlc")?,
            device_id: row.try_get("device_id")?,
        };
        let fields_stamp: Option<String> = row.try_get("field_hlcs_stamp")?;
        if fields_stamp.as_deref() == Some(version.stamp().as_str()) {
            if let Some(Value::Object(map)) = row.try_get::<Option<Value>, _>("field_hlcs")? {
                version.fields = map
                    .into_iter()
                    .filter_map(|(k, v)| match v {
                        Value::String(s) if is_valid_field_stamp(&s) => Some((k, s)),
                        _ => None,
                    })
                    .collect();
            }
        }
        Ok(Stored {
            entity: row.try_get("entity")?,
            id: row.try_get("id")?,
            workspace_id: row.try_get("workspace_id")?,
            version: version.complete(),
            server_seq: row.try_get("server_seq")?,
            updated_at: row.try_get("updated_at")?,
        })
    }

    /// The wire record; `fields` only for a request that knows field stamps.
    fn to_server_record(&self, with_fields: bool) -> ServerRecord {
        ServerRecord {
            entity: self.entity.clone(),
            id: self.id.clone(),
            workspace_id: self.workspace_id.clone(),
            data: self.version.data.clone().map(Value::Object),
            fields: with_fields.then(|| self.version.fields.clone()),
            version: self.version.version,
            hlc: self.version.hlc.clone(),
            deleted: self.version.deleted,
            device_id: self.version.device_id.clone(),
            server_seq: self.server_seq,
            updated_at: self.updated_at,
            hidden: false,
        }
    }
}

type RecordKey = (Stream, String, String);

/// The stored versions of the records `wanted` names, by `(stream, entity, id)`.
async fn load_stored(
    conn: &mut PgConnection,
    wanted: &HashMap<Stream, Vec<(String, String)>>,
) -> Result<HashMap<RecordKey, Stored>, sqlx::Error> {
    let mut stored = HashMap::new();
    for (stream, keys) in wanted {
        let (entities, ids): (Vec<&str>, Vec<&str>) =
            keys.iter().map(|(e, i)| (e.as_str(), i.as_str())).unzip();
        let rows = sqlx::query(stream.statements().select)
            .bind(stream.key())
            .bind(&entities)
            .bind(&ids)
            .fetch_all(&mut *conn)
            .await?;
        for row in &rows {
            let s = Stored::from_row(row)?;
            stored.insert((*stream, s.entity.clone(), s.id.clone()), s);
        }
    }
    Ok(stored)
}

/// The stored version of one record of `stream`.
pub(crate) async fn load_one(
    conn: &mut PgConnection,
    stream: Stream,
    entity: &str,
    id: &str,
) -> Result<Option<Stored>, sqlx::Error> {
    let mut wanted = HashMap::new();
    wanted.insert(stream, vec![(entity.to_string(), id.to_string())]);
    Ok(load_stored(conn, &wanted)
        .await?
        .remove(&(stream, entity.to_string(), id.to_string())))
}

/// The stored versions of every record of `entity` in `stream` (purges included).
pub(crate) async fn load_entity(
    conn: &mut PgConnection,
    stream: Stream,
    entity: &str,
) -> Result<Vec<Stored>, sqlx::Error> {
    let rows = sqlx::query(stream.statements().select_entity)
        .bind(stream.key())
        .bind(entity)
        .fetch_all(conn)
        .await?;
    rows.iter().map(Stored::from_row).collect()
}

/// Stores `result` as the new version of `rec`'s record with a new `server_seq`, which it returns.
async fn store(
    conn: &mut PgConnection,
    stream: Stream,
    rec: &PushRecord,
    result: &Version,
    now_ms: i64,
) -> Result<i64, sqlx::Error> {
    store_version(
        conn,
        stream,
        (&rec.entity, &rec.id, &rec.workspace_id),
        result,
        now_ms,
    )
    .await
}

/// Stores `result` as the new version of the record `(entity, id, workspace_id)` of `stream` with a new `server_seq`,
/// which it returns. The stream must be locked, so that its sequence numbers become visible in order.
pub(crate) async fn store_version(
    conn: &mut PgConnection,
    stream: Stream,
    (entity, id, workspace_id): (&str, &str, &str),
    result: &Version,
    now_ms: i64,
) -> Result<i64, sqlx::Error> {
    let fields = Value::Object(
        result
            .fields
            .iter()
            .map(|(k, s)| (k.clone(), Value::String(s.clone())))
            .collect(),
    );
    sqlx::query_scalar(stream.statements().upsert)
        .bind(stream.key())
        .bind(entity)
        .bind(id)
        .bind(workspace_id)
        .bind(result.data.clone().map(Value::Object))
        .bind(fields)
        .bind(result.stamp())
        .bind(result.version)
        .bind(&result.hlc)
        .bind(result.deleted)
        .bind(&result.device_id)
        .bind(now_ms)
        .fetch_one(conn)
        .await
}

// ---------------------------------------------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------------------------------------------

/// `POST /v1/sync/push {"records": [Record]}` → `{"accepted", "merged", "rejected", "refused"}` (version 2:
/// `{"accepted", "rejected"}`).
///
/// Pushes are serialized per workspace: the transaction locks the user's row (when the push holds personal records),
/// then the row of each project it names that the caller is a member of, in project id order, before it draws
/// sequence numbers; they become visible at commit, in order, so a concurrent pull of one workspace can never skip
/// one. Membership is read again after the project's lock, so a member removed (or a project deleted) a moment ago is
/// refused at once.
///
/// A project task stored with a member's person newly in its `assignees` records a `task_assigned` event for that
/// member (not for the caller), in the same transaction ([`crate::notifications`]).
pub async fn push(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
    ApiJson(body): ApiJson<PushBody>,
) -> Result<Json<PushResponse>, ApiError> {
    let personal = auth.workspace_id.to_string();
    let records = validate(body.records, &personal, version)?;
    let with_fields = version >= FIELDS_SINCE;
    let mut response = PushResponse::new(version, records.len());
    if records.is_empty() {
        return Ok(Json(response));
    }

    let has_personal = records.iter().any(|r| r.workspace_id == personal);
    let project_ids: BTreeSet<Uuid> = records
        .iter()
        .filter(|r| r.workspace_id != personal)
        .filter_map(|r| parse_workspace_id(&r.workspace_id))
        .collect();

    let now_ms = chrono::Utc::now().timestamp_millis();
    let mut tx = state.pool.begin().await?;
    if has_personal {
        sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE")
            .bind(auth.user_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::Unauthorized)?;
    }
    // BTreeSet: project id order.
    let mut roles: HashMap<String, (Uuid, Role)> = HashMap::new();
    for project_id in project_ids {
        if let Some(role) = projects::lock_for_push(&mut tx, project_id, auth.user_id).await? {
            if role == Role::Developer && version < ROLES_SINCE {
                // A version-3 client would not understand what a developer is refused.
                return Err(ApiError::UnsupportedProtocol);
            }
            roles.insert(project_id.to_string(), (project_id, role));
        }
    }

    let stream_of = |rec: &PushRecord| -> Option<(Stream, Option<Role>)> {
        if rec.workspace_id == personal {
            Some((Stream::Personal(auth.user_id), None))
        } else {
            roles
                .get(&rec.workspace_id)
                .map(|(id, role)| (Stream::Project(*id), Some(*role)))
        }
    };
    let mut wanted: HashMap<Stream, Vec<(String, String)>> = HashMap::new();
    for rec in &records {
        if let Some((stream, _)) = stream_of(rec) {
            wanted
                .entry(stream)
                .or_default()
                .push((rec.entity.clone(), rec.id.clone()));
        }
    }
    let mut stored = load_stored(&mut tx, &wanted).await?;
    let mut assignments = Assignments::default();

    for rec in records {
        let Some((stream, role)) = stream_of(&rec) else {
            if let Some(refused) = response.refused.as_mut() {
                refused.push(Refused {
                    entity: rec.entity,
                    id: rec.id,
                    workspace_id: rec.workspace_id,
                    reason: NOT_MEMBER,
                });
            }
            continue;
        };
        let key: RecordKey = (stream, rec.entity.clone(), rec.id.clone());
        let current_owned = stored.get(&key).cloned();
        let current = current_owned.as_ref();

        // A project's own workspaces record (its name) is the owner's, and it is never deleted through a push.
        let project_workspace = matches!(stream, Stream::Project(_)) && rec.entity == WORKSPACES;
        if project_workspace && (role != Some(Role::Owner) || rec.deleted || rec.data.is_none()) {
            let current = current.ok_or_else(|| {
                ApiError::internal(
                    "a project has no workspaces record (it is stored at registration)",
                )
            })?;
            response.rejected.push(WithServerRecord {
                entity: rec.entity,
                id: rec.id,
                server_record: current.to_server_record(with_fields),
            });
            continue;
        }

        // A project's people are its members' people, which only the server adds ([`projects::ensure_member_person`]):
        // a person it does not hold (or holds purged) is refused, whoever pushes it.
        if matches!(stream, Stream::Project(_))
            && rec.entity == PEOPLE
            && current.is_none_or(|c| c.version.data.is_none())
        {
            if let Some(refused) = response.refused.as_mut() {
                refused.push(Refused {
                    entity: rec.entity,
                    id: rec.id,
                    workspace_id: rec.workspace_id,
                    reason: FORBIDDEN,
                });
            }
            continue;
        }

        if let (Some(Role::Developer), Stream::Project(project_id)) = (role, stream) {
            let person = projects::member_person_id(project_id, auth.user_id).to_string();
            let tasks_visible = if TASK_CHILDREN.contains(&rec.entity.as_str()) {
                let mut names: Vec<String> = Vec::new();
                for data in [
                    current.and_then(|c| c.version.data.as_ref()),
                    rec.data.as_ref(),
                ] {
                    if let Some(task_id) = task_id_of(data) {
                        names.push(task_id.to_string());
                    }
                }
                let mut visible = (!names.is_empty()).then_some(true);
                for task_id in &names {
                    if !task_visible(&mut tx, &mut stored, stream, task_id, &person).await? {
                        visible = Some(false);
                    }
                }
                visible
            } else {
                None
            };
            let check = developer_may_write(
                &rec,
                current.and_then(|c| c.version.data.as_ref()),
                current.is_some(),
                &person,
                tasks_visible,
            );
            match (check, current) {
                (DeveloperCheck::Allowed, _) => {}
                (DeveloperCheck::Rejected, Some(current)) => {
                    response.rejected.push(WithServerRecord {
                        entity: rec.entity,
                        id: rec.id,
                        server_record: current.to_server_record(with_fields),
                    });
                    continue;
                }
                (DeveloperCheck::Rejected, None) | (DeveloperCheck::Refused(_), _) => {
                    let reason = match check {
                        DeveloperCheck::Refused(reason) => reason,
                        _ => FORBIDDEN,
                    };
                    if let Some(refused) = response.refused.as_mut() {
                        refused.push(Refused {
                            entity: rec.entity,
                            id: rec.id,
                            workspace_id: rec.workspace_id,
                            reason,
                        });
                    }
                    continue;
                }
            }
        }

        let pushed = rec.to_version();
        let mut result = match current {
            None => pushed.clone(),
            Some(current) => merge(&current.version, &pushed),
        };
        // What the server decides of a task: its number, and in a project its assignees (members only). A change of
        // either carries a server stamp, so the push is `merged` and the client takes the server's value.
        if rec.entity == BOARD_TASKS && result.data.is_some() {
            numbers::settle(&mut tx, stream, &rec.id, &mut result).await?;
            if let Stream::Project(project_id) = stream {
                projects::keep_live_assignees(&mut tx, project_id, &mut result).await?;
            }
        }
        let unchanged = current.filter(|c| c.version == result).cloned();
        let now = match unchanged {
            Some(same) => same,
            None => {
                let server_seq = store(&mut tx, stream, &rec, &result, now_ms).await?;
                if let (Stream::Project(project_id), Some(before)) = (stream, current) {
                    let assignees =
                        |v: &Version| v.data.as_ref().and_then(|d| d.get(ASSIGNEES)).cloned();
                    if rec.entity == BOARD_TASKS && assignees(&before.version) != assignees(&result)
                    {
                        resequence_children(&mut tx, project_id, &rec.id).await?;
                    }
                }
                if let (Stream::Project(project_id), BOARD_TASKS) = (stream, rec.entity.as_str()) {
                    let before = current.map(|c| &c.version);
                    assignments
                        .task_stored(&mut tx, project_id, auth.user_id, &rec.id, before, &result)
                        .await?;
                }
                if project_workspace {
                    if let Some(Value::String(name)) =
                        result.data.as_ref().and_then(|d| d.get("name"))
                    {
                        projects::follow_name(&mut tx, stream.key(), name).await?;
                    }
                }
                let now = Stored {
                    entity: rec.entity.clone(),
                    id: rec.id.clone(),
                    workspace_id: rec.workspace_id.clone(),
                    version: result,
                    server_seq,
                    updated_at: now_ms,
                };
                stored.insert(key, now.clone());
                now
            }
        };

        let accepted = if with_fields {
            won_everything(&pushed, &now.version)
        } else {
            // Version 2: the push won when the result has its record stamp (every key it sent is at that stamp).
            now.version.hlc == pushed.hlc && now.version.device_id == pushed.device_id
        };
        if accepted {
            response.accepted.push(Accepted {
                entity: rec.entity,
                id: rec.id,
                server_seq: now.server_seq,
            });
        } else {
            let answer = WithServerRecord {
                entity: rec.entity,
                id: rec.id,
                server_record: now.to_server_record(with_fields),
            };
            match response.merged.as_mut() {
                Some(merged) => merged.push(answer),
                None => response.rejected.push(answer),
            }
        }
    }
    notifications::record(&mut tx, auth.user_id, &assignments.events).await?;
    tx.commit().await?;
    tracing::debug!(
        user_id = %auth.user_id,
        accepted = response.accepted.len(),
        merged = response.merged.as_ref().map_or(0, Vec::len),
        rejected = response.rejected.len(),
        refused = response.refused.as_ref().map_or(0, Vec::len),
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

/// The workspace a pull reads: `?workspace` absent or the caller's workspace id → personal; a project id → that
/// project when the caller is a member of it now (`404` otherwise), with the caller's member person when it is a
/// developer there (`426` for a version-3 request). A version-2 request always pulls the personal workspace.
async fn pull_stream(
    state: &AppState,
    auth: &AuthUser,
    version: u32,
    params: &HashMap<String, String>,
) -> Result<(Stream, Option<String>), ApiError> {
    let personal = Ok((Stream::Personal(auth.user_id), None));
    if version < PROJECTS_SINCE {
        return personal;
    }
    let Some(workspace) = params.get("workspace") else {
        return personal;
    };
    if *workspace == auth.workspace_id.to_string() {
        return personal;
    }
    let project_id = parse_workspace_id(workspace).ok_or_else(|| {
        ApiError::field(
            "workspace",
            "workspace must be a workspace id (a UUID in lowercase with hyphens).",
        )
    })?;
    match projects::role_of(&state.pool, project_id, auth.user_id).await? {
        Some(Role::Developer) if version < ROLES_SINCE => Err(ApiError::UnsupportedProtocol),
        Some(Role::Developer) => Ok((
            Stream::Project(project_id),
            Some(projects::member_person_id(project_id, auth.user_id).to_string()),
        )),
        Some(_) => Ok((Stream::Project(project_id), None)),
        None => Err(ApiError::Missing(projects::PROJECT_NOT_FOUND)),
    }
}

/// `GET /v1/sync/pull?since=<seq>&limit=<n>&workspace=<id>` → the workspace's records with `server_seq > since`,
/// ascending, of the entities the request's protocol version knows.
pub async fn pull(
    State(state): State<AppState>,
    auth: AuthUser,
    ClientProtocol(version): ClientProtocol,
    ApiQuery(params): ApiQuery<HashMap<String, String>>,
) -> Result<Json<PullResponse>, ApiError> {
    let (since, limit) = pull_params(&params)?;
    let (stream, developer) = pull_stream(&state, &auth, version, &params).await?;
    let query = sqlx::query(match developer {
        Some(_) => DEVELOPER_PULL,
        None => stream.statements().pull,
    })
    .bind(stream.key())
    .bind(since)
    .bind(limit + 1)
    .bind(known_entities(version))
    .bind(PULL_PAGE_BYTES);
    let rows = match &developer {
        Some(person) => query.bind(person),
        None => query,
    }
    .fetch_all(&state.pool)
    .await?;
    let page_rows: i64 = match rows.first() {
        Some(row) => row.try_get("page_rows")?,
        None => 0,
    };
    let with_fields = version >= FIELDS_SINCE;
    let records = rows
        .iter()
        .take(limit as usize)
        .map(|row| {
            let mut record = Stored::from_row(row)?.to_server_record(with_fields);
            if developer.is_some() && row.try_get::<bool, _>("hidden")? {
                record.hidden = true;
                record.data = None;
                record.fields = None;
            }
            Ok(record)
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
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
    const PROJECT: &str = "0190a5d0-0000-4000-8000-0000000000aa";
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

    fn object(v: Value) -> Option<Map<String, Value>> {
        v.as_object().cloned()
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
    fn workspace_ids_are_canonical_uuids() {
        assert!(parse_workspace_id(WS).is_some());
        for bad in [
            "",
            "x",
            "0190A5D0-0000-4000-8000-000000000001",
            "0190a5d000004000800000000000000 1",
            "0190a5d0000040008000000000000001",
            "{0190a5d0-0000-4000-8000-000000000001}",
            "urn:uuid:0190a5d0-0000-4000-8000-000000000001",
        ] {
            assert!(parse_workspace_id(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn valid_records() {
        for version in [MIN_PROTOCOL_VERSION, N] {
            let records = validate(
                vec![rec(), with(json!({"data": null, "deleted": true}))],
                WS,
                version,
            )
            .unwrap();
            assert_eq!(records[0].data, object(json!({ "title": "x" })));
            assert_eq!(records[0].fields, None);
            assert_eq!(records[1].data, None);
            // The workspace record itself, and NUL inside data (replaced).
            let ws = with(
                json!({"entity": "workspaces", "id": WS, "data": {"name": "a\u{0}b", "k\u{0}": 1}}),
            );
            let parsed = validate(vec![ws], WS, version).unwrap();
            assert_eq!(
                parsed[0].data,
                object(json!({ "name": "a\u{FFFD}b", "k\u{FFFD}": 1 }))
            );
            assert!(validate(Vec::new(), WS, version).unwrap().is_empty());
        }
    }

    #[test]
    fn version_3_records_may_name_a_project_and_field_stamps() {
        let task = with(json!({
            "workspace_id": PROJECT,
            "data": { "title": "x", "k\u{0}": 1 },
            "fields": {
                "title": "001731340800000-00000/d1",
                "k\u{0}": "001731340700000-00000/zz",
                "deleted": "001731340700000-00000/d0"
            }
        }));
        let ws = with(json!({ "entity": "workspaces", "id": PROJECT, "workspace_id": PROJECT }));
        // Any workspace id is valid input: whether the caller may write there is decided per record.
        let other = with(json!({ "workspace_id": "not-a-project", "fields": null }));
        let parsed = validate(vec![task, ws, other], WS, 3).unwrap();
        assert_eq!(parsed[0].workspace_id, PROJECT);
        let fields = parsed[0].fields.clone().unwrap();
        assert_eq!(
            fields.keys().collect::<Vec<_>>(),
            ["deleted", "k\u{FFFD}", "title"]
        );
        assert_eq!(parsed[1].entity, "workspaces");
        assert_eq!(parsed[2].fields, None);
        let version = parsed[0].to_version();
        assert_eq!(version.fields["k\u{FFFD}"], "001731340700000-00000/zz");
        assert_eq!(version.fields["deleted"], "001731340700000-00000/d0");

        // Version 2: the personal workspace only, and field stamps are ignored.
        assert_eq!(
            error_field_in(vec![with(json!({ "workspace_id": PROJECT }))], 2),
            "records[0].workspace_id"
        );
        let v2 = validate(vec![with(json!({ "fields": { "title": "bogus" } }))], WS, 2).unwrap();
        assert_eq!(v2[0].fields, None);
    }

    #[test]
    fn each_invalid_field_is_named() {
        let stamp_at = |wall: u64, dev: &str| format!("{wall:015}-00000/{dev}");
        for (patch, field) in [
            (
                json!({"entity": "board_task_assignees"}),
                "records[1].entity",
            ),
            (json!({"entity": 5}), "records[1].entity"),
            (json!({"id": ""}), "records[1].id"),
            (json!({"id": "x".repeat(65)}), "records[1].id"),
            (json!({"id": "a\u{0}"}), "records[1].id"),
            (
                json!({"workspace_id": "<remove>"}),
                "records[1].workspace_id",
            ),
            (json!({"workspace_id": ""}), "records[1].workspace_id"),
            (
                json!({"workspace_id": "w".repeat(65)}),
                "records[1].workspace_id",
            ),
            (
                json!({"entity": "workspaces", "id": "not-the-workspace"}),
                "records[1].id",
            ),
            (
                json!({"entity": "workspaces", "id": WS, "workspace_id": PROJECT}),
                "records[1].id",
            ),
            (
                json!({"entity": "notes", "workspace_id": PROJECT}),
                "records[1].entity",
            ),
            (
                json!({"entity": "notes", "workspace_id": "someone-else"}),
                "records[1].entity",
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
            (json!({"fields": []}), "records[1].fields"),
            (json!({"fields": "x"}), "records[1].fields"),
            (json!({"fields": {"title": 5}}), "records[1].fields"),
            (
                json!({"fields": {"title": "001731340800000-00000"}}),
                "records[1].fields.title",
            ),
            (
                json!({"fields": {"title": "001731340800000-00000/"}}),
                "records[1].fields.title",
            ),
            (
                json!({"fields": {"title": format!("001731340800000-00000/{}", "d".repeat(65))}}),
                "records[1].fields.title",
            ),
            // Newer than the record's stamp (001731340800000-00000/d1): a later HLC, or a greater device id.
            (
                json!({"fields": {"title": stamp_at(1_731_340_800_001, "d1")}}),
                "records[1].fields.title",
            ),
            (
                json!({"fields": {"deleted": stamp_at(1_731_340_800_000, "d2")}}),
                "records[1].fields.deleted",
            ),
            // Only keys of data, and deleted.
            (
                json!({"fields": {"nope": stamp_at(1, "d1")}}),
                "records[1].fields.nope",
            ),
            (
                json!({"data": null, "fields": {"title": stamp_at(1, "d1")}}),
                "records[1].fields.title",
            ),
        ] {
            assert_eq!(
                error_field(vec![rec(), with(patch.clone())]),
                field,
                "{patch}"
            );
        }
        assert_eq!(error_field(vec![rec(), json!(5)]), "records[1]");
        // The record's own stamp, and a purge's deleted stamp, are fine.
        assert!(validate(
            vec![
                with(json!({"fields": {"title": stamp_at(1_731_340_800_000, "d1")}})),
                with(
                    json!({"data": null, "deleted": true, "fields": {"deleted": stamp_at(1, "x")}})
                ),
            ],
            WS,
            N
        )
        .is_ok());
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
    fn field_messages_are_sentences() {
        let message = |patch: Value| match validate(vec![with(patch)], WS, N) {
            Err(err) => err.message(),
            Ok(_) => panic!("expected an error"),
        };
        assert_eq!(
            message(json!({"fields": {"title": "x"}})),
            "records[0].fields.title is not a valid field stamp."
        );
        assert_eq!(
            message(json!({"fields": {"title": "999999999999999-00000/d1"}})),
            "records[0].fields.title is newer than the record's stamp."
        );
        assert_eq!(
            message(json!({"entity": "notes", "workspace_id": PROJECT})),
            "records[0].entity is notes, which belongs to the personal workspace only."
        );
        assert_eq!(
            message(json!({"entity": "drawing_elements", "workspace_id": PROJECT})),
            "records[0].entity is drawing_elements, which belongs to the personal workspace only."
        );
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
                "notes",
                "board_task_updates",
                "board_fields",
                "board_field_values",
                "drawings",
                "drawing_elements"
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
        assert_eq!(known_entities(2), names[..6]);
        assert_eq!(known_entities(3), names[..9]);
        assert_eq!(known_entities(4), names[..9]);
        assert_eq!(known_entities(5), names);
        assert!(entity_known("drawings", 5) && entity_known("drawing_elements", 5));
        assert!(!entity_known("drawings", 4) && !entity_known("drawing_elements", 4));
        assert_eq!(known_entities(MIN_PROTOCOL_VERSION), names[..6]);
        assert!(entity_known("board_task_updates", 3));
        assert!(!entity_known("board_task_updates", 2));
        assert!(entity_known("board_fields", 3) && entity_known("board_field_values", 3));
        assert!(!entity_known("board_fields", 2) && !entity_known("board_field_values", 2));
        assert!(entity_known("notes", 2));
        assert!(!entity_known("notes", 1));
        assert!(entity_known("board_tasks", 1));
        assert!(!entity_known("board_task_assignees", 3));
    }

    #[test]
    fn an_entity_newer_than_the_request_is_refused_like_an_unknown_one() {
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
    fn push_answers_by_version() {
        let v3 = serde_json::to_value(PushResponse::new(3, 0)).unwrap();
        assert_eq!(
            v3,
            json!({ "accepted": [], "merged": [], "rejected": [], "refused": [] })
        );
        let v2 = serde_json::to_value(PushResponse::new(2, 0)).unwrap();
        assert_eq!(v2, json!({ "accepted": [], "rejected": [] }));
    }

    #[test]
    fn statements_name_their_table() {
        assert!(PERSONAL_STATEMENTS
            .select
            .contains("FROM records WHERE user_id = $1"));
        assert!(PERSONAL_STATEMENTS
            .upsert
            .contains("ON CONFLICT (user_id, entity, id)"));
        assert!(PERSONAL_STATEMENTS
            .pull
            .contains("FROM records WHERE user_id = $1"));
        assert!(PROJECT_STATEMENTS
            .select
            .contains("FROM project_records WHERE project_id = $1"));
        assert!(PROJECT_STATEMENTS
            .upsert
            .starts_with("INSERT INTO project_records (project_id, entity"));
        assert!(PROJECT_STATEMENTS
            .pull
            .contains("FROM project_records WHERE project_id = $1"));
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
