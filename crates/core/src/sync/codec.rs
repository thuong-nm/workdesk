//! One row of a synced table ↔ one sync record (`docs/sync-protocol.md` → Entities, Record, Fields and conflicts).
//!
//! `data` holds exactly the fields of the protocol's entity table; the envelope (`id`, `workspace_id`, `version`,
//! `hlc`, `deleted`, `device_id`) travels beside it, and `fields` holds the stamp of every key of `data` and of
//! `deleted` (the row's `field_hlcs`, written out completely). A task's `assignees` is the ordered list of its
//! people's ids (`board_task_assignees` by `position`). Decoding ignores unknown fields and uses the column default
//! for missing ones, so a newer client can add fields without breaking this one.

use std::collections::BTreeMap;

use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde_json::{Map, Value};

use super::fields::{is_valid_stamp, stamp, DELETED};
use super::wire::SyncRecord;
use crate::Result;

/// How a `data` field maps to its column.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    /// `TEXT NOT NULL`; the value written when the field is missing.
    Text(&'static str),
    /// `INTEGER NOT NULL` (0 when missing).
    Int,
    /// Nullable `INTEGER` (`null` when missing).
    OptInt,
    /// Nullable `TEXT` (`null` when missing).
    OptText,
    /// `TEXT NOT NULL` holding a JSON value (any JSON on the wire); the JSON text written when the field is missing.
    Json(&'static str),
    /// Nullable `TEXT` holding a JSON value; `NULL` = `null` (also when missing).
    OptJson,
}

#[derive(Debug)]
pub(crate) struct Field {
    pub name: &'static str,
    pub kind: Kind,
}

/// A synced table as the codec sees it.
#[derive(Debug)]
pub(crate) struct EntitySpec {
    pub table: &'static str,
    /// `false` for `workspaces` (its record's `workspace_id` is its own id).
    pub has_workspace_column: bool,
    pub fields: &'static [Field],
    /// The task's `assignees` list travels in `data`.
    pub assignees: bool,
}

const fn f(name: &'static str, kind: Kind) -> Field {
    Field { name, kind }
}

/// A missing sort key becomes a valid one (an empty key would break later moves in that list).
const DEFAULT_SORT_KEY: &str = "V";

static SPECS: [EntitySpec; 11] = [
    EntitySpec {
        table: "workspaces",
        has_workspace_column: false,
        fields: &[
            f("name", Kind::Text("")),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
            // A project's code and icon ("" = none); since migration 0006, no protocol bump (new keys only).
            f("code", Kind::Text("")),
            f("icon", Kind::Text("")),
        ],
        assignees: false,
    },
    EntitySpec {
        table: "people",
        has_workspace_column: true,
        fields: &[
            f("name", Kind::Text("")),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
            // '' or a data:image URL; written by the server on a member's person (migration 0010, D121).
            f("avatar", Kind::Text("")),
        ],
        assignees: false,
    },
    EntitySpec {
        table: "board_columns",
        has_workspace_column: true,
        fields: &[
            f("name", Kind::Text("")),
            f("color", Kind::Text("pencil")),
            f("sort_key", Kind::Text(DEFAULT_SORT_KEY)),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
            // 0 / 1 (protocol 3).
            f("done", Kind::Int),
        ],
        assignees: false,
    },
    EntitySpec {
        table: "board_task_types",
        has_workspace_column: true,
        fields: &[
            f("name", Kind::Text("")),
            f("color", Kind::Text("yellow")),
            f("sort_key", Kind::Text(DEFAULT_SORT_KEY)),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
        ],
        assignees: false,
    },
    EntitySpec {
        table: "board_tasks",
        has_workspace_column: true,
        fields: &[
            f("column_id", Kind::Text("")),
            f("title", Kind::Text("")),
            f("type_id", Kind::OptText),
            f("source", Kind::Text("")),
            f("description", Kind::Text("")),
            f("sort_key", Kind::Text(DEFAULT_SORT_KEY)),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
            // Calendar dates "YYYY-MM-DD" (null = not set); since migration 0005, protocol 3.
            f("start_date", Kind::OptText),
            f("due_date", Kind::OptText),
            // "urgent" | "high" | "medium" | "low" (null = none); since migration 0006, no protocol bump.
            f("priority", Kind::OptText),
            // Since migration 0010, no protocol bump: the task's number on its board (null = none yet; D119), its
            // source detail (Markdown; D120), and who created it (name, and person id on the board; D122).
            f("number", Kind::OptInt),
            f("source_detail", Kind::Text("")),
            f("created_by", Kind::Text("")),
            f("created_by_person", Kind::Text("")),
        ],
        assignees: true,
    },
    EntitySpec {
        table: "notes",
        has_workspace_column: true,
        fields: &[
            f("title", Kind::Text("")),
            f("body", Kind::Text("")),
            // 0 / 1.
            f("pinned", Kind::Int),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
        ],
        assignees: false,
    },
    // A task's update (protocol 3).
    EntitySpec {
        table: "board_task_updates",
        has_workspace_column: true,
        fields: &[
            f("task_id", Kind::Text("")),
            // ms since the Unix epoch, UTC: when it happened.
            f("at", Kind::Int),
            f("text", Kind::Text("")),
            f("author", Kind::Text("")),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
            // Added in 1.2 without a protocol bump (migration 0007, D94): '' = written, 'move' = a column change,
            // with the columns' names as they were then.
            f("kind", Kind::Text("")),
            f("from_column", Kind::Text("")),
            f("to_column", Kind::Text("")),
            // The author's person id on the board ('' = none); since migration 0010 (D122).
            f("author_person", Kind::Text("")),
        ],
        assignees: false,
    },
    // A board's custom field (protocol 3).
    EntitySpec {
        table: "board_fields",
        has_workspace_column: true,
        fields: &[
            f("name", Kind::Text("")),
            f("kind", Kind::Text("text")),
            // [{"id", "name", "color"}] for select and multi_select.
            f("options", Kind::Json("[]")),
            // 0 / 1.
            f("show_on_card", Kind::Int),
            f("sort_key", Kind::Text(DEFAULT_SORT_KEY)),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
        ],
        assignees: false,
    },
    // A task's value of a custom field (protocol 3); its id is deterministic (see `board::fields`).
    EntitySpec {
        table: "board_field_values",
        has_workspace_column: true,
        fields: &[
            f("task_id", Kind::Text("")),
            f("field_id", Kind::Text("")),
            f("value", Kind::OptJson),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
        ],
        assignees: false,
    },
    // A drawing (protocol 5, personal workspace only).
    EntitySpec {
        table: "drawings",
        has_workspace_column: true,
        fields: &[
            f("title", Kind::Text("")),
            // 0 / 1.
            f("pinned", Kind::Int),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
        ],
        assignees: false,
    },
    // One element of a drawing (protocol 5); each property a key of its own, merged per field (D104).
    EntitySpec {
        table: "drawing_elements",
        has_workspace_column: true,
        fields: &[
            f("drawing_id", Kind::Text("")),
            f("kind", Kind::Text("")),
            f("shape", Kind::Text("")),
            f("sort_key", Kind::Text(DEFAULT_SORT_KEY)),
            f("group_id", Kind::Text("")),
            f("geometry", Kind::Json("{}")),
            f("style", Kind::Json("{}")),
            f("text", Kind::Text("")),
            f("binding", Kind::Json("{}")),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
        ],
        assignees: false,
    },
];

/// The codec spec of a wire entity, or `None` for an entity this client does not know.
pub(crate) fn spec(entity: &str) -> Option<&'static EntitySpec> {
    SPECS.iter().find(|s| s.table == entity)
}

impl EntitySpec {
    /// The keys of a row's `field_hlcs`: the `data` keys this client stores (a task's `assignees` included) and
    /// `deleted`.
    pub(crate) fn wire_keys(&self) -> Vec<&'static str> {
        let mut keys: Vec<&'static str> = self.fields.iter().map(|f| f.name).collect();
        if self.assignees {
            keys.push(ASSIGNEES);
        }
        keys.push(DELETED);
        keys
    }
}

/// A row's `fields`: the stamp of every wire key from its `field_hlcs` (`''` or a missing key = the row's stamp). A
/// stored stamp that is malformed or newer than the row's own is replaced by the row's stamp (the server refuses
/// both, which would block the push for good).
pub(crate) fn row_fields(
    spec: &EntitySpec,
    field_hlcs: &str,
    hlc: &str,
    device_id: &str,
) -> BTreeMap<String, String> {
    let row = stamp(hlc, device_id);
    let stored: Map<String, Value> = match serde_json::from_str::<Value>(field_hlcs) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    };
    spec.wire_keys()
        .into_iter()
        .map(|k| {
            let s = stored
                .get(k)
                .and_then(Value::as_str)
                .filter(|s| is_valid_stamp(s) && *s <= row.as_str())
                .map_or_else(|| row.clone(), str::to_string);
            (k.to_string(), s)
        })
        .collect()
}

/// The `field_hlcs` of a row whose own stamp is `row_stamp`: the stamps of the wire keys in `fields` that differ
/// from the row's stamp (keys this client does not store are left out; a key it lacks reads as the row's stamp).
/// The same canonical form the stamping triggers write, so two devices holding the same version store the same text.
pub(crate) fn field_hlcs_json(
    spec: &EntitySpec,
    fields: Option<&BTreeMap<String, String>>,
    row_stamp: &str,
) -> String {
    let Some(fields) = fields else {
        return String::new();
    };
    let kept: Map<String, Value> = spec
        .wire_keys()
        .into_iter()
        .filter_map(|k| {
            fields
                .get(k)
                .filter(|s| s.as_str() != row_stamp)
                .map(|s| (k.to_string(), Value::String(s.clone())))
        })
        .collect();
    if kept.is_empty() {
        String::new()
    } else {
        Value::Object(kept).to_string()
    }
}

/// `data` with the values of the fields this client stores written as the row would store them (the same JSON
/// [`encode`] produces), so a remote version compares equal to the local one when they hold the same values.
/// Unknown keys are kept as they are; missing keys stay missing.
pub(crate) fn canonical(spec: &EntitySpec, data: &Map<String, Value>) -> Map<String, Value> {
    let mut out = data.clone();
    for field in spec.fields {
        if data.contains_key(field.name) {
            let v = match (&field.kind, field_value(field, data)) {
                (Kind::Json(_) | Kind::OptJson, SqlValue::Text(s)) => json_column(&s),
                (_, SqlValue::Text(s)) => Value::String(replace_nul(s)),
                (_, SqlValue::Integer(i)) => Value::from(i),
                _ => Value::Null,
            };
            out.insert(field.name.to_string(), v);
        }
    }
    if spec.assignees && data.contains_key(ASSIGNEES) {
        out.insert(
            ASSIGNEES.to_string(),
            Value::Array(assignees_of(data).into_iter().map(Value::String).collect()),
        );
    }
    out
}

/// The JSON object key of a task's ordered person ids.
pub(crate) const ASSIGNEES: &str = "assignees";

/// The server stores `data` as JSONB, which cannot hold U+0000: NUL characters are sent as U+FFFD.
fn replace_nul(s: String) -> String {
    if s.contains('\0') {
        s.replace('\0', "\u{FFFD}")
    } else {
        s
    }
}

/// The JSON value a JSON column holds (unparseable text reads as `null`), NUL characters replaced.
fn json_column(text: &str) -> Value {
    scrub_nul(serde_json::from_str(text).unwrap_or(Value::Null))
}

/// `v` with U+0000 replaced by U+FFFD in every string and key (see [`replace_nul`]).
fn scrub_nul(v: Value) -> Value {
    match v {
        Value::String(s) => Value::String(replace_nul(s)),
        Value::Array(items) => Value::Array(items.into_iter().map(scrub_nul).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (replace_nul(k), scrub_nul(v)))
                .collect(),
        ),
        other => other,
    }
}

/// Reads the row `id` as a record (`None` when it does not exist) and whether it is dirty.
pub(crate) fn encode(
    conn: &Connection,
    spec: &EntitySpec,
    id: &str,
) -> Result<Option<(SyncRecord, bool)>> {
    let ws_col = if spec.has_workspace_column {
        "workspace_id"
    } else {
        "id"
    };
    let names: Vec<&str> = spec.fields.iter().map(|f| f.name).collect();
    let sql = format!(
        "SELECT {ws_col}, version, hlc, deleted, device_id, dirty, field_hlcs, {} FROM {} WHERE id = ?1",
        names.join(", "),
        spec.table
    );
    const FIRST: usize = 7;
    let row = conn
        .prepare_cached(&sql)?
        .query_row([id], |r| {
            let mut data = Map::new();
            for (i, field) in spec.fields.iter().enumerate() {
                let v = match field.kind {
                    Kind::Text(_) => Value::String(replace_nul(r.get::<_, String>(FIRST + i)?)),
                    Kind::Int => Value::from(r.get::<_, i64>(FIRST + i)?),
                    Kind::OptInt => r
                        .get::<_, Option<i64>>(FIRST + i)?
                        .map_or(Value::Null, Value::from),
                    Kind::OptText => match r.get::<_, Option<String>>(FIRST + i)? {
                        Some(s) => Value::String(replace_nul(s)),
                        None => Value::Null,
                    },
                    Kind::Json(_) | Kind::OptJson => match r.get::<_, Option<String>>(FIRST + i)? {
                        Some(s) => json_column(&s),
                        None => Value::Null,
                    },
                };
                data.insert(field.name.to_string(), v);
            }
            let hlc: String = r.get(2)?;
            let device_id: String = r.get(4)?;
            let field_hlcs: String = r.get(6)?;
            Ok((
                SyncRecord {
                    entity: spec.table.to_string(),
                    id: id.to_string(),
                    workspace_id: r.get(0)?,
                    data: Some(Value::Object(data)),
                    fields: Some(row_fields(spec, &field_hlcs, &hlc, &device_id)),
                    version: r.get(1)?,
                    hlc,
                    deleted: r.get::<_, i64>(3)? != 0,
                    device_id,
                    server_seq: None,
                    updated_at: None,
                    hidden: false,
                },
                r.get::<_, i64>(5)? != 0,
            ))
        })
        .optional()?;
    let Some((mut rec, dirty)) = row else {
        return Ok(None);
    };
    if spec.assignees {
        let ids = assignee_ids(conn, id)?;
        if let Some(Value::Object(data)) = rec.data.as_mut() {
            data.insert(
                ASSIGNEES.into(),
                Value::Array(ids.into_iter().map(Value::String).collect()),
            );
        }
    }
    Ok(Some((rec, dirty)))
}

/// A task's person ids in their saved order.
pub(crate) fn assignee_ids(conn: &Connection, task_id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT person_id FROM board_task_assignees WHERE task_id = ?1 ORDER BY position, person_id",
    )?;
    let rows = stmt.query_map([task_id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn text(v: Option<&Value>, default: &str) -> String {
    match v {
        None | Some(Value::Null) => default.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => 0,
    }
}

fn opt_text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    }
}

/// The column value of `field` in `data` (missing → column default; unknown keys are never read).
pub(crate) fn field_value(field: &Field, data: &Map<String, Value>) -> SqlValue {
    let v = data.get(field.name);
    match field.kind {
        Kind::Text(default) => SqlValue::Text(text(v, default)),
        Kind::Int => SqlValue::Integer(int(v)),
        Kind::OptInt => match v {
            None | Some(Value::Null) => SqlValue::Null,
            v => SqlValue::Integer(int(v)),
        },
        Kind::OptText => opt_text(v).map_or(SqlValue::Null, SqlValue::Text),
        Kind::Json(default) => match v {
            None | Some(Value::Null) => SqlValue::Text(default.to_string()),
            Some(v) => SqlValue::Text(v.to_string()),
        },
        Kind::OptJson => match v {
            None | Some(Value::Null) => SqlValue::Null,
            Some(v) => SqlValue::Text(v.to_string()),
        },
    }
}

/// A text field of `data` as the row would store it.
pub(crate) fn text_field(
    spec: &EntitySpec,
    data: &Map<String, Value>,
    name: &str,
) -> Option<String> {
    let field = spec.fields.iter().find(|f| f.name == name)?;
    match field_value(field, data) {
        SqlValue::Text(s) => Some(s),
        _ => None,
    }
}

/// Whether `person` is a person of the workspace `ws` here (a task may only name its own board's people).
pub(crate) fn is_person_of(conn: &Connection, person: &str, ws: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM people WHERE id = ?1 AND workspace_id = ?2")?
        .query_row([person, ws], |_| Ok(()))
        .optional()?
        .is_some())
}

/// The value a row stores for a wire key (a `data` key or a task's `assignees`) that a version lacks: its column
/// default (an empty list for `assignees`).
pub(crate) fn default_value(spec: &EntitySpec, key: &str) -> Value {
    if key == ASSIGNEES {
        return Value::Array(Vec::new());
    }
    match spec.fields.iter().find(|f| f.name == key) {
        Some(field) => canonical(spec, &Map::from_iter([(key.to_string(), Value::Null)]))
            .remove(field.name)
            .unwrap_or(Value::Null),
        None => Value::Null,
    }
}

/// The ordered, de-duplicated person ids of a task's `data` (non-strings ignored).
pub(crate) fn assignees_of(data: &Map<String, Value>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(Value::Array(items)) = data.get(ASSIGNEES) {
        for id in items.iter().filter_map(Value::as_str) {
            if !out.iter().any(|o| o == id) {
                out.push(id.to_string());
            }
        }
    }
    out
}

/// Writes a remote version as it is: the record's envelope and field stamps, `dirty = 0`. The caller holds stamping
/// suppression. For a task, the assignees are replaced (unknown person ids skipped); returns how many were skipped.
#[cfg(test)]
pub(crate) fn write_remote(
    conn: &Connection,
    spec: &EntitySpec,
    rec: &SyncRecord,
    data: &Map<String, Value>,
) -> Result<usize> {
    write_version(conn, spec, rec, data, false, true)
}

/// Writes a version of a row (a remote one, or the merge of the local and a remote one): its values, envelope and
/// field stamps, with `dirty` as given. The caller holds stamping suppression. `replace_assignees`: for a task, its
/// assignees become `data.assignees` (unknown person ids skipped; returns how many were skipped).
pub(crate) fn write_version(
    conn: &Connection,
    spec: &EntitySpec,
    rec: &SyncRecord,
    data: &Map<String, Value>,
    dirty: bool,
    replace_assignees: bool,
) -> Result<usize> {
    let mut names: Vec<&str> = vec!["id"];
    let mut values: Vec<SqlValue> = vec![SqlValue::Text(rec.id.clone())];
    if spec.has_workspace_column {
        names.push("workspace_id");
        values.push(SqlValue::Text(rec.workspace_id.clone()));
    }
    for field in spec.fields {
        names.push(field.name);
        values.push(field_value(field, data));
    }
    names.extend([
        "deleted",
        "hlc",
        "dirty",
        "version",
        "device_id",
        "field_hlcs",
    ]);
    values.extend([
        SqlValue::Integer(i64::from(rec.deleted)),
        SqlValue::Text(rec.hlc.clone()),
        SqlValue::Integer(i64::from(dirty)),
        SqlValue::Integer(rec.version),
        SqlValue::Text(rec.device_id.clone()),
        SqlValue::Text(field_hlcs_json(spec, rec.fields.as_ref(), &rec.stamp())),
    ]);
    let placeholders: Vec<String> = (1..=names.len()).map(|i| format!("?{i}")).collect();
    let updates: Vec<String> = names[1..]
        .iter()
        .map(|n| format!("{n} = excluded.{n}"))
        .collect();
    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({}) ON CONFLICT (id) DO UPDATE SET {}",
        spec.table,
        names.join(", "),
        placeholders.join(", "),
        updates.join(", ")
    );
    conn.prepare_cached(&sql)?
        .execute(params_from_iter(values))?;
    if !spec.assignees || !replace_assignees {
        return Ok(0);
    }
    conn.prepare_cached("DELETE FROM board_task_assignees WHERE task_id = ?1")?
        .execute([&rec.id])?;
    let mut skipped = 0;
    let mut position = 0i64;
    for person in assignees_of(data) {
        if !is_person_of(conn, &person, &rec.workspace_id)? {
            skipped += 1;
            continue;
        }
        conn.prepare_cached(
            "INSERT INTO board_task_assignees (task_id, person_id, position) VALUES (?1, ?2, ?3)",
        )?
        .execute(params![rec.id, person, position])?;
        position += 1;
    }
    Ok(skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{self, NewTask};
    use crate::Store;

    #[test]
    fn every_synced_table_has_a_spec_matching_its_columns() {
        let store = Store::open_in_memory().unwrap();
        for table in super::super::SYNCED_TABLES {
            let spec = spec(table).expect("spec");
            let mut stmt = store
                .conn()
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
                .unwrap();
            let cols: Vec<String> = stmt
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            let envelope = [
                "id",
                "workspace_id",
                "deleted",
                "hlc",
                "dirty",
                "version",
                "device_id",
                "field_hlcs",
            ];
            let mut data_cols: Vec<&str> = cols
                .iter()
                .map(String::as_str)
                .filter(|c| !envelope.contains(c))
                .collect();
            let mut fields: Vec<&str> = spec.fields.iter().map(|f| f.name).collect();
            data_cols.sort_unstable();
            fields.sort_unstable();
            assert_eq!(
                data_cols, fields,
                "{table}: a new column must be added to the codec and to docs/sync-protocol.md"
            );
        }
        assert!(spec("board_task_assignees").is_none());
    }

    #[test]
    fn task_round_trip_with_ordered_assignees() {
        let mut store = Store::open_in_memory().unwrap();
        let t = board::create_task(
            &mut store,
            None,
            NewTask {
                title: "Ship\u{0}it".into(),
                task_type: Some("Bug".into()),
                assignees: vec!["Bình".into(), "An".into()],
                description: "## Notes".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let spec = spec("board_tasks").unwrap();
        let (rec, dirty) = encode(store.conn(), spec, &t.id).unwrap().unwrap();
        assert!(dirty);
        assert_eq!(rec.workspace_id, store.workspace_id());
        let data = rec.data.as_ref().unwrap().as_object().unwrap();
        let mut keys: Vec<&str> = data.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "assignees",
                "column_id",
                "created_at",
                "created_by",
                "created_by_person",
                "description",
                "due_date",
                "number",
                "priority",
                "sort_key",
                "source",
                "source_detail",
                "start_date",
                "title",
                "type_id",
                "updated_at",
            ]
        );
        assert_eq!(data["title"], "Ship\u{FFFD}it", "NUL is sent as U+FFFD");
        let names: Vec<String> = t.assignees.iter().map(|p| p.id.clone()).collect();
        assert_eq!(data["assignees"], serde_json::json!(names));
        assert_eq!(data["type_id"], serde_json::json!(t.type_id));
    }

    #[test]
    fn decoding_ignores_unknown_fields_and_defaults_missing_ones() {
        let spec = spec("board_tasks").unwrap();
        let data: Map<String, Value> = serde_json::from_value(serde_json::json!({
            "column_id": "c1",
            "title": "From the future",
            "estimate": 3,
            "assignees": ["p1", "p2", "p1", 7]
        }))
        .unwrap();
        let values: Vec<SqlValue> = spec.fields.iter().map(|f| field_value(f, &data)).collect();
        assert_eq!(
            values,
            vec![
                SqlValue::Text("c1".into()),
                SqlValue::Text("From the future".into()),
                SqlValue::Null,
                SqlValue::Text(String::new()),
                SqlValue::Text(String::new()),
                SqlValue::Text(DEFAULT_SORT_KEY.into()),
                SqlValue::Integer(0),
                SqlValue::Integer(0),
                SqlValue::Null,
                SqlValue::Null,
                SqlValue::Null,
                // number, source_detail, created_by, created_by_person (migration 0010)
                SqlValue::Null,
                SqlValue::Text(String::new()),
                SqlValue::Text(String::new()),
                SqlValue::Text(String::new()),
            ]
        );
        assert_eq!(assignees_of(&data), ["p1", "p2"]);
        let col = super::spec("board_columns").unwrap();
        assert_eq!(
            text_field(col, &Map::new(), "color").as_deref(),
            Some("pencil")
        );
        let ty = super::spec("board_task_types").unwrap();
        assert_eq!(
            text_field(ty, &Map::new(), "color").as_deref(),
            Some("yellow")
        );
    }

    #[test]
    fn task_dates_and_updates_round_trip() {
        let mut a = Store::open_in_memory().unwrap();
        let t = board::create_task(
            &mut a,
            None,
            NewTask {
                title: "Dated".into(),
                start_date: Some("2026-03-01".into()),
                due_date: Some("2026-03-14".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let u = board::add_task_update(
            &mut a,
            None,
            &t.id,
            board::NewTaskUpdate {
                at: Some(1_773_446_400_000),
                text: "Kick-off with \"Huế\" team\n- notes".into(),
                author: "Ada".into(),
            },
        )
        .unwrap();
        let encoded = |store: &Store, entity: &str, id: &str| {
            encode(store.conn(), spec(entity).unwrap(), id)
                .unwrap()
                .unwrap()
        };
        let (task_rec, _) = encoded(&a, "board_tasks", &t.id);
        let task_data = task_rec.data.as_ref().unwrap();
        assert_eq!(task_data["start_date"], "2026-03-01");
        assert_eq!(task_data["due_date"], "2026-03-14");
        let (update_rec, dirty) = encoded(&a, "board_task_updates", &u.id);
        assert!(dirty);
        assert_eq!(
            update_rec.data,
            Some(serde_json::json!({
                "task_id": t.id,
                "at": 1_773_446_400_000i64,
                "text": "Kick-off with \"Huế\" team\n- notes",
                "author_person": "",
                "author": "Ada",
                "created_at": u.created_at,
                "updated_at": u.updated_at,
                "kind": "",
                "from_column": "",
                "to_column": "",
            }))
        );
        let (column_rec, _) = encoded(&a, "board_columns", &t.column_id);

        // Written as remote versions on another device (same workspace), then read back the same.
        let mut b = Store::open_in_memory().unwrap();
        b.set_workspace_id(a.workspace_id());
        {
            let _quiet = b.sync_suppression().suppress();
            b.write(|tx| {
                tx.execute(
                    "INSERT INTO workspaces (id, name, created_at, updated_at) VALUES (?1, 'W', 1, 1)",
                    [a.workspace_id()],
                )?;
                for rec in [&column_rec, &task_rec, &update_rec] {
                    let data = rec.data.as_ref().unwrap().as_object().unwrap();
                    write_remote(tx, spec(&rec.entity).unwrap(), rec, data)?;
                }
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(board::get_task(&b, None, &t.id).unwrap(), t);
        assert_eq!(
            board::list_task_updates(&b, None, &t.id).unwrap(),
            std::slice::from_ref(&u)
        );
        for rec in [&task_rec, &update_rec] {
            let (back, dirty) = encoded(&b, &rec.entity, &rec.id);
            assert!(!dirty, "a remote version is clean");
            assert_eq!(&back, rec);
        }
    }

    #[test]
    fn note_round_trip() {
        use crate::notes::{self, NewNote};
        let mut a = Store::open_in_memory().unwrap();
        let n = notes::create_note(
            &mut a,
            NewNote {
                title: Some("Trip to Huế".into()),
                body: Some("# Day 1\n- \"quotes\" and \\ backslashes\n".into()),
                pinned: Some(true),
            },
        )
        .unwrap();
        let spec = spec("notes").unwrap();
        let (rec, dirty) = encode(a.conn(), spec, &n.id).unwrap().unwrap();
        assert!(dirty);
        assert_eq!(rec.entity, "notes");
        assert_eq!(rec.workspace_id, a.workspace_id());
        assert!(!rec.deleted);
        let data = rec.data.as_ref().unwrap().as_object().unwrap();
        assert_eq!(
            Value::Object(data.clone()),
            serde_json::json!({
                "title": "Trip to Huế",
                "body": "# Day 1\n- \"quotes\" and \\ backslashes\n",
                "pinned": 1,
                "created_at": n.created_at,
                "updated_at": n.updated_at,
            })
        );

        // Written as a remote version on another device (same workspace), then read back the same.
        let mut b = Store::open_in_memory().unwrap();
        b.set_workspace_id(a.workspace_id());
        {
            let _quiet = b.sync_suppression().suppress();
            b.write(|tx| {
                tx.execute(
                    "INSERT INTO workspaces (id, name, created_at, updated_at) VALUES (?1, 'W', 1, 1)",
                    [a.workspace_id()],
                )?;
                write_remote(tx, spec, &rec, data)
            })
            .unwrap();
        }
        assert_eq!(notes::get_note(&b, &n.id).unwrap(), n);
        let (back, dirty) = encode(b.conn(), spec, &n.id).unwrap().unwrap();
        assert!(!dirty, "a remote version is clean");
        assert_eq!(back, rec);

        // A note from a newer client: unknown fields ignored, missing ones defaulted, `true` read as pinned.
        let data: Map<String, Value> = serde_json::from_value(serde_json::json!({
            "title": "Later", "pinned": true, "color": "pink"
        }))
        .unwrap();
        let values: Vec<SqlValue> = spec.fields.iter().map(|f| field_value(f, &data)).collect();
        assert_eq!(
            values,
            vec![
                SqlValue::Text("Later".into()),
                SqlValue::Text(String::new()),
                SqlValue::Integer(1),
                SqlValue::Integer(0),
                SqlValue::Integer(0),
            ]
        );
    }
}
