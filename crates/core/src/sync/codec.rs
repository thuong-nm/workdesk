//! One row of a synced table ↔ one sync record (`docs/sync-protocol.md` → Entities, Record).
//!
//! `data` holds exactly the fields of the protocol's entity table; the envelope (`id`, `workspace_id`, `version`,
//! `hlc`, `deleted`, `device_id`) travels beside it. A task's `assignees` is the ordered list of its people's ids
//! (`board_task_assignees` by `position`). Decoding ignores unknown fields and uses the column default for missing
//! ones, so a newer client can add fields without breaking this one.

use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde_json::{Map, Value};

use super::wire::SyncRecord;
use crate::Result;

/// How a `data` field maps to its column.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    /// `TEXT NOT NULL`; the value written when the field is missing.
    Text(&'static str),
    /// `INTEGER NOT NULL` (0 when missing).
    Int,
    /// Nullable `TEXT` (`null` when missing).
    OptText,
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

static SPECS: [EntitySpec; 6] = [
    EntitySpec {
        table: "workspaces",
        has_workspace_column: false,
        fields: &[
            f("name", Kind::Text("")),
            f("created_at", Kind::Int),
            f("updated_at", Kind::Int),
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
];

/// The codec spec of a wire entity, or `None` for an entity this client does not know.
pub(crate) fn spec(entity: &str) -> Option<&'static EntitySpec> {
    SPECS.iter().find(|s| s.table == entity)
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
        "SELECT {ws_col}, version, hlc, deleted, device_id, dirty, {} FROM {} WHERE id = ?1",
        names.join(", "),
        spec.table
    );
    let row = conn
        .prepare_cached(&sql)?
        .query_row([id], |r| {
            let mut data = Map::new();
            for (i, field) in spec.fields.iter().enumerate() {
                let v = match field.kind {
                    Kind::Text(_) => Value::String(replace_nul(r.get::<_, String>(6 + i)?)),
                    Kind::Int => Value::from(r.get::<_, i64>(6 + i)?),
                    Kind::OptText => match r.get::<_, Option<String>>(6 + i)? {
                        Some(s) => Value::String(replace_nul(s)),
                        None => Value::Null,
                    },
                };
                data.insert(field.name.to_string(), v);
            }
            Ok((
                SyncRecord {
                    entity: spec.table.to_string(),
                    id: id.to_string(),
                    workspace_id: r.get(0)?,
                    data: Some(Value::Object(data)),
                    version: r.get(1)?,
                    hlc: r.get(2)?,
                    deleted: r.get::<_, i64>(3)? != 0,
                    device_id: r.get(4)?,
                    server_seq: None,
                    updated_at: None,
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
        Kind::OptText => opt_text(v).map_or(SqlValue::Null, SqlValue::Text),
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

/// Writes a remote version as it is: the record's envelope, `dirty = 0`. The caller holds stamping suppression.
/// For a task, the assignees are replaced (unknown person ids skipped); returns how many were skipped.
pub(crate) fn write_remote(
    conn: &Connection,
    spec: &EntitySpec,
    rec: &SyncRecord,
    data: &Map<String, Value>,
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
    names.extend(["deleted", "hlc", "dirty", "version", "device_id"]);
    values.extend([
        SqlValue::Integer(i64::from(rec.deleted)),
        SqlValue::Text(rec.hlc.clone()),
        SqlValue::Integer(0),
        SqlValue::Integer(rec.version),
        SqlValue::Text(rec.device_id.clone()),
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
    if !spec.assignees {
        return Ok(0);
    }
    conn.prepare_cached("DELETE FROM board_task_assignees WHERE task_id = ?1")?
        .execute([&rec.id])?;
    let mut skipped = 0;
    let mut position = 0i64;
    for person in assignees_of(data) {
        let known = conn
            .prepare_cached("SELECT 1 FROM people WHERE id = ?1")?
            .query_row([&person], |_| Ok(()))
            .optional()?
            .is_some();
        if !known {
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
                "description",
                "sort_key",
                "source",
                "title",
                "type_id",
                "updated_at"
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
            "priority": "high",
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
