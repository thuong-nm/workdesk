//! Custom fields: a board's own task properties, as in Notion (`docs/sync-protocol.md` → Entities, "Custom fields").
//!
//! A field ([`Field`]) belongs to one board. A task's value of a field is a row of its own (`board_field_values`)
//! whose id is deterministic ([`field_value_id`]), so two devices setting the same field of the same task write one
//! record. Values are stored as their wire JSON (`text`/`url` a string, `number` a number, `select` an option id,
//! `multi_select` an array of option ids, `date` `"YYYY-MM-DD"`, `checkbox` 0/1; `NULL` = empty) and read as
//! [`FieldValue`]s: a checkbox is a bool, option ids the field no longer has are left out.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::str::FromStr;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{dates, key_for_position, tasks, Position, Task};
use crate::projects::{board_name, scope};
use crate::text::{collapse_spaces, name_key};
use crate::{now_ms, sortkey, validate_color, Error, Result, Store, COLORS};

/// Most active fields a board can have.
pub const MAX_FIELDS: usize = 50;
/// Most options a select or multi-select field can have.
pub const MAX_OPTIONS: usize = 100;
/// Longest field or option name, in characters.
pub const MAX_FIELD_NAME: usize = 100;
/// Longest text value, in characters.
pub const MAX_TEXT_VALUE: usize = 10_000;
/// Longest URL value, in characters.
pub const MAX_URL_VALUE: usize = 2_048;

/// A custom field value as the app and Claude see it: a string (`text`, `url`, `date`, `select` option id), a number,
/// a bool (`checkbox`) or an array of option ids (`multi_select`); `null` = empty.
pub type FieldValue = Value;

/// What a field holds. Never changes after the field is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Select,
    MultiSelect,
    Date,
    Checkbox,
    Url,
}

impl FieldKind {
    pub const ALL: [FieldKind; 7] = [
        FieldKind::Text,
        FieldKind::Number,
        FieldKind::Select,
        FieldKind::MultiSelect,
        FieldKind::Date,
        FieldKind::Checkbox,
        FieldKind::Url,
    ];

    /// The wire name (`"multi_select"`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            FieldKind::Text => "text",
            FieldKind::Number => "number",
            FieldKind::Select => "select",
            FieldKind::MultiSelect => "multi_select",
            FieldKind::Date => "date",
            FieldKind::Checkbox => "checkbox",
            FieldKind::Url => "url",
        }
    }

    /// Select and multi-select fields have options.
    pub fn has_options(self) -> bool {
        matches!(self, FieldKind::Select | FieldKind::MultiSelect)
    }
}

impl fmt::Display for FieldKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for FieldKind {
    type Err = Error;

    /// A kind by its wire name (case-insensitive; `-` and spaces read as `_`).
    fn from_str(s: &str) -> Result<Self> {
        let k = s.trim().to_lowercase().replace(['-', ' '], "_");
        FieldKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == k)
            .ok_or_else(|| {
                Error::Invalid(format!(
                    "\"{s}\" is not a kind of field. Use one of: {}.",
                    FieldKind::ALL.map(FieldKind::as_str).join(", ")
                ))
            })
    }
}

/// An option of a select or multi-select field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldOption {
    /// Unique within its field.
    pub id: String,
    pub name: String,
    /// Palette role (see [`crate::COLORS`]).
    pub color: String,
}

/// An option as given to [`create_field`] / [`update_field`]: without an id it is a new option; without a colour it
/// gets one of the palette in turn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldOptionInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub id: String,
    pub name: String,
    pub kind: FieldKind,
    /// Select and multi-select fields only; `[]` otherwise.
    pub options: Vec<FieldOption>,
    /// Shown on the task cards of the board.
    pub show_on_card: bool,
    pub sort_key: String,
    /// Deleted (its values are kept, hidden, until it is restored).
    pub deleted: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A partial update of a field: `None` leaves it as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldPatch {
    pub name: Option<String>,
    /// The full list of options (select and multi-select fields). An option without an id is new; an option left out
    /// is removed (task values that name it read as without it).
    pub options: Option<Vec<FieldOptionInput>>,
    pub show_on_card: Option<bool>,
}

const SELECT: &str =
    "SELECT id, name, kind, options, show_on_card, sort_key, deleted, created_at, updated_at,
        workspace_id
     FROM board_fields";

/// A field and its board.
struct Row {
    field: Field,
    workspace_id: String,
}

/// The options stored on a field (malformed entries from other clients left out).
fn parse_options(json: &str) -> Vec<FieldOption> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|o| {
            let id = o.get("id")?.as_str()?.to_string();
            let name = o.get("name")?.as_str()?.to_string();
            let color = o
                .get("color")
                .and_then(Value::as_str)
                .filter(|c| COLORS.contains(c))
                .unwrap_or("pencil")
                .to_string();
            (!id.is_empty()).then_some(FieldOption { id, name, color })
        })
        .collect()
}

/// The JSON text a field's options are stored as (through [`Value`], as the codec writes a remote version, so the two
/// compare equal).
fn options_json(options: &[FieldOption]) -> String {
    Value::Array(
        options
            .iter()
            .map(|o| serde_json::json!({ "id": o.id, "name": o.name, "color": o.color }))
            .collect(),
    )
    .to_string()
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    let kind: String = r.get(2)?;
    Ok(Row {
        field: Field {
            id: r.get(0)?,
            name: r.get(1)?,
            // A kind this client does not know (a newer client's) reads as text.
            kind: kind.parse().unwrap_or(FieldKind::Text),
            options: parse_options(&r.get::<_, String>(3)?),
            show_on_card: r.get::<_, i64>(4)? != 0,
            sort_key: r.get(5)?,
            deleted: r.get::<_, i64>(6)? != 0,
            created_at: r.get(7)?,
            updated_at: r.get(8)?,
        },
        workspace_id: r.get(9)?,
    })
}

/// The fields of the board `ws`, in order (deleted ones after the others, when asked for).
pub(crate) fn list(conn: &Connection, ws: &str, include_deleted: bool) -> Result<Vec<Field>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE workspace_id = ?1 AND (deleted = 0 OR ?2) ORDER BY deleted, sort_key, id"
    ))?;
    let rows = stmt.query_map(params![ws, include_deleted], row)?;
    Ok(rows
        .map(|r| r.map(|r| r.field))
        .collect::<rusqlite::Result<_>>()?)
}

/// The custom fields of `project`'s board (`None` = the current project), in order; deleted ones too (last) when
/// `include_deleted`.
pub fn list_fields(
    store: &Store,
    project: Option<&str>,
    include_deleted: bool,
) -> Result<Vec<Field>> {
    let ws = scope(store.conn(), store.workspace_id(), project)?;
    list(store.conn(), &ws, include_deleted)
}

/// A field of the board `ws` by id (deleted ones included) or by case-insensitive name (active ones). The id of a field
/// on another board is an error that names that board.
fn resolve(conn: &Connection, ws: &str, key: &str) -> Result<Field> {
    let key = key.trim();
    let by_id = conn
        .prepare_cached(&format!("{SELECT} WHERE id = ?1"))?
        .query_row([key], row)
        .optional()?;
    if let Some(found) = by_id {
        if found.workspace_id != ws {
            return Err(Error::Invalid(format!(
                "The field \"{}\" is in the project \"{}\", not in \"{}\". Name that project to work on it.",
                found.field.name,
                board_name(conn, &found.workspace_id)?,
                board_name(conn, ws)?
            )));
        }
        return Ok(found.field);
    }
    let active = list(conn, ws, false)?;
    let k = name_key(key);
    active
        .iter()
        .find(|f| name_key(&f.name) == k)
        .cloned()
        .ok_or_else(|| {
            Error::not_found(
                "field",
                key,
                active.iter().map(|f| f.name.clone()).collect(),
            )
        })
}

/// A custom field of `project` by id or (case-insensitive) name.
pub fn resolve_field(store: &Store, project: Option<&str>, key: &str) -> Result<Field> {
    let ws = scope(store.conn(), store.workspace_id(), project)?;
    resolve(store.conn(), &ws, key)
}

/// A field name: trimmed (inner runs of spaces collapsed), 1–100 characters, not the name of another active field of
/// the board.
fn valid_name(conn: &Connection, ws: &str, name: &str, except: Option<&str>) -> Result<String> {
    let name = collapse_spaces(name);
    if name.is_empty() {
        return Err(Error::Invalid("A field needs a name.".into()));
    }
    if name.chars().count() > MAX_FIELD_NAME {
        return Err(Error::Invalid(format!(
            "Field names can be at most {MAX_FIELD_NAME} characters."
        )));
    }
    let k = name_key(&name);
    if list(conn, ws, false)?
        .iter()
        .any(|f| Some(f.id.as_str()) != except && name_key(&f.name) == k)
    {
        return Err(Error::Invalid(format!(
            "There is already a field called \"{name}\" on this board. Pick another name."
        )));
    }
    Ok(name)
}

fn check_room(conn: &Connection, ws: &str) -> Result<()> {
    if list(conn, ws, false)?.len() >= MAX_FIELDS {
        return Err(Error::Invalid(format!(
            "A board can have at most {MAX_FIELDS} fields. Delete one you no longer use first."
        )));
    }
    Ok(())
}

/// Checks a field's options: only select and multi-select fields have some; at most 100; names 1–100 characters and
/// unique (case-insensitive) within the field; colours from the palette (a missing one: the next of the palette).
/// An option without an id gets a new one.
fn valid_options(kind: FieldKind, options: &[FieldOptionInput]) -> Result<Vec<FieldOption>> {
    if !kind.has_options() {
        if options.is_empty() {
            return Ok(Vec::new());
        }
        return Err(Error::Invalid(format!(
            "Only select and multi-select fields have options; this one is a {kind} field."
        )));
    }
    if options.len() > MAX_OPTIONS {
        return Err(Error::Invalid(format!(
            "A field can have at most {MAX_OPTIONS} options."
        )));
    }
    let mut out: Vec<FieldOption> = Vec::with_capacity(options.len());
    for (i, o) in options.iter().enumerate() {
        let name = collapse_spaces(&o.name);
        if name.is_empty() {
            return Err(Error::Invalid("An option needs a name.".into()));
        }
        if name.chars().count() > MAX_FIELD_NAME {
            return Err(Error::Invalid(format!(
                "Option names can be at most {MAX_FIELD_NAME} characters."
            )));
        }
        let k = name_key(&name);
        if out.iter().any(|p| name_key(&p.name) == k) {
            return Err(Error::Invalid(format!(
                "There are two options called \"{name}\". Option names must differ."
            )));
        }
        let id = match o.id.as_deref().map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) if out.iter().any(|p| p.id == id) => {
                return Err(Error::Invalid(format!(
                    "Two options have the id \"{id}\". Leave the id out for a new option."
                )))
            }
            Some(id) => id.to_string(),
            None => crate::new_id(),
        };
        let color = match o.color.as_deref() {
            Some(c) => validate_color(c)?,
            None => COLORS[i % COLORS.len()].to_string(),
        };
        out.push(FieldOption { id, name, color });
    }
    Ok(out)
}

/// Sort keys of the active fields except `skip`, in order.
fn ordered_keys(conn: &Connection, ws: &str, skip: Option<&str>) -> Result<Vec<(String, String)>> {
    Ok(list(conn, ws, false)?
        .into_iter()
        .filter(|f| Some(f.id.as_str()) != skip)
        .map(|f| (f.id, f.sort_key))
        .collect())
}

/// A sort key for `position` among the active fields, re-spreading them first if keys got too long.
fn key_at(conn: &Connection, ws: &str, skip: Option<&str>, position: &Position) -> Result<String> {
    let ordered = ordered_keys(conn, ws, skip)?;
    if let Some(k) = key_for_position(&ordered, position, "field")? {
        return Ok(k);
    }
    for ((id, _), key) in ordered.iter().zip(sortkey::spread(ordered.len())) {
        conn.execute(
            "UPDATE board_fields SET sort_key = ?2 WHERE id = ?1",
            params![id, key],
        )?;
    }
    let ordered = ordered_keys(conn, ws, skip)?;
    key_for_position(&ordered, position, "field")?
        .ok_or_else(|| Error::Invalid("could not compute a field position".into()))
}

/// Inserts a field (at the end of the board's fields).
fn insert(
    conn: &Connection,
    ws: &str,
    id: &str,
    name: &str,
    kind: FieldKind,
    options: &[FieldOption],
    show_on_card: bool,
) -> Result<()> {
    let key = key_at(conn, ws, None, &Position::Bottom)?;
    conn.execute(
        "INSERT INTO board_fields (id, workspace_id, name, kind, options, show_on_card, sort_key, created_at,
                                   updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![
            id,
            ws,
            name,
            kind.as_str(),
            options_json(options),
            show_on_card,
            key,
            now_ms()
        ],
    )?;
    Ok(())
}

fn load(conn: &Connection, id: &str) -> Result<Field> {
    Ok(conn
        .prepare_cached(&format!("{SELECT} WHERE id = ?1"))?
        .query_row([id], row)?
        .field)
}

/// Adds a custom field at the end of `project`'s fields (`options`: select and multi-select only).
pub fn create_field(
    store: &mut Store,
    project: Option<&str>,
    name: &str,
    kind: FieldKind,
    options: Vec<FieldOptionInput>,
) -> Result<Field> {
    let personal = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its custom fields")?;
        check_room(tx, &ws)?;
        let name = valid_name(tx, &ws, name, None)?;
        let options = valid_options(kind, &options)?;
        let id = crate::new_id();
        insert(tx, &ws, &id, &name, kind, &options, false)?;
        Ok(id)
    })?;
    load(store.conn(), &id)
}

/// Renames a field, replaces its options and/or shows or hides it on the cards. Its kind never changes.
pub fn update_field(
    store: &mut Store,
    project: Option<&str>,
    field: &str,
    patch: FieldPatch,
) -> Result<Field> {
    let personal = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its custom fields")?;
        let f = resolve(tx, &ws, field)?;
        if f.deleted {
            return Err(Error::Invalid(format!(
                "The field \"{}\" was deleted. Restore it first to change it.",
                f.name
            )));
        }
        let name = match &patch.name {
            Some(n) => valid_name(tx, &ws, n, Some(&f.id))?,
            None => f.name.clone(),
        };
        let options = match &patch.options {
            Some(o) => valid_options(f.kind, o)?,
            None => f.options.clone(),
        };
        let show = patch.show_on_card.unwrap_or(f.show_on_card);
        if name != f.name || options != f.options || show != f.show_on_card {
            tx.execute(
                "UPDATE board_fields SET name = ?2, options = ?3, show_on_card = ?4, updated_at = ?5 WHERE id = ?1",
                params![f.id, name, options_json(&options), show, now_ms()],
            )?;
        }
        Ok(f.id)
    })?;
    load(store.conn(), &id)
}

/// Moves a field to `position` among the board's active fields.
pub fn move_field(
    store: &mut Store,
    project: Option<&str>,
    field: &str,
    position: Position,
) -> Result<Field> {
    let personal = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its custom fields")?;
        let f = resolve(tx, &ws, field)?;
        if f.deleted {
            return Err(Error::Invalid(format!(
                "The field \"{}\" was deleted. Restore it first to move it.",
                f.name
            )));
        }
        let key = key_at(tx, &ws, Some(&f.id), &position)?;
        tx.execute(
            "UPDATE board_fields SET sort_key = ?2, updated_at = ?3 WHERE id = ?1",
            params![f.id, key, now_ms()],
        )?;
        Ok(f.id)
    })?;
    load(store.conn(), &id)
}

/// Moves a field to the trash: its values are kept, hidden, until [`restore_field`] brings it back or [`purge_field`]
/// deletes it for good.
pub fn delete_field(store: &mut Store, project: Option<&str>, field: &str) -> Result<Field> {
    let personal = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its custom fields")?;
        let f = resolve(tx, &ws, field)?;
        if !f.deleted {
            tx.execute(
                "UPDATE board_fields SET deleted = 1, updated_at = ?2 WHERE id = ?1",
                params![f.id, now_ms()],
            )?;
        }
        Ok(f.id)
    })?;
    load(store.conn(), &id)
}

/// Brings back a deleted field (by id), with its values, at the end of the board's fields. Its name must not be taken
/// by another active field meanwhile.
pub fn restore_field(store: &mut Store, project: Option<&str>, field: &str) -> Result<Field> {
    let personal = store.workspace_id().to_string();
    let id = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its custom fields")?;
        let f = resolve(tx, &ws, field)?;
        if !f.deleted {
            return Ok(f.id);
        }
        check_room(tx, &ws)?;
        let k = name_key(&f.name);
        if list(tx, &ws, false)?.iter().any(|o| name_key(&o.name) == k) {
            return Err(Error::Invalid(format!(
                "Another field is called \"{}\" now. Rename it first, then restore this one.",
                f.name
            )));
        }
        let key = key_at(tx, &ws, Some(&f.id), &Position::Bottom)?;
        tx.execute(
            "UPDATE board_fields SET deleted = 0, sort_key = ?2, updated_at = ?3 WHERE id = ?1",
            params![f.id, key, now_ms()],
        )?;
        Ok(f.id)
    })?;
    load(store.conn(), &id)
}

/// Deletes a field in the trash for good, with every task's value of it (each value's purge is synced too, D96).
pub fn purge_field(store: &mut Store, project: Option<&str>, field: &str) -> Result<()> {
    let personal = store.workspace_id().to_string();
    store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        crate::projects::require_manager(tx, &ws, "change its custom fields")?;
        let f = resolve(tx, &ws, field)?;
        if !f.deleted {
            return Err(Error::Invalid(format!(
                "The field \"{}\" is not in the trash. Delete it first; only fields in the trash can be deleted for \
                 good.",
                f.name
            )));
        }
        tx.execute("DELETE FROM board_fields WHERE id = ?1", [&f.id])?;
        Ok(())
    })
}

/// When each field in `project`'s trash went there (ms since the epoch, by field id), as [`super::trashed_at`] for
/// tasks. A field that was never stamped has no entry: its `updated_at` is the best answer then.
pub fn fields_trashed_at(store: &Store, project: Option<&str>) -> Result<HashMap<String, i64>> {
    let ws = scope(store.conn(), store.workspace_id(), project)?;
    tasks::deleted_stamps(store.conn(), &ws, "board_fields")
}

/// The id of a task's value of a field (`docs/sync-protocol.md` → Entities): UUID v5 with the workspace id as namespace
/// and `"board_field_values/<task_id>/<field_id>"` as name.
pub fn field_value_id(workspace_id: &str, task_id: &str, field_id: &str) -> String {
    crate::sync::seed_id(
        workspace_id,
        "board_field_values",
        &format!("{task_id}/{field_id}"),
    )
}

fn option_by_key<'a>(field: &'a Field, key: &str) -> Result<&'a FieldOption> {
    let key = key.trim();
    let k = name_key(key);
    field
        .options
        .iter()
        .find(|o| o.id == key)
        .or_else(|| field.options.iter().find(|o| name_key(&o.name) == k))
        .ok_or_else(|| {
            Error::Invalid(format!(
                "\"{key}\" is not an option of the field \"{}\". Options: {}.",
                field.name,
                if field.options.is_empty() {
                    "none yet (add some to the field first)".to_string()
                } else {
                    field
                        .options
                        .iter()
                        .map(|o| o.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            ))
        })
}

/// A finite number as JSON, a whole one as an integer (so `3` and `3.0` are the same value).
fn number(f: f64) -> Option<Value> {
    if !f.is_finite() {
        return None;
    }
    if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
        return Some(Value::from(f as i64));
    }
    serde_json::Number::from_f64(f).map(Value::Number)
}

/// Checks a value given for `field` and returns its wire form (`None` = empty).
fn to_wire(field: &Field, value: &Value) -> Result<Option<Value>> {
    if value.is_null() {
        return Ok(None);
    }
    let name = &field.name;
    let wrong = |what: &str| {
        Err(Error::Invalid(format!(
            "The field \"{name}\" is a {} field: give {what}, or null to clear it.",
            field.kind
        )))
    };
    match field.kind {
        FieldKind::Text | FieldKind::Url => {
            let Some(s) = value.as_str() else {
                return wrong("a string");
            };
            let s = s.trim();
            let max = if field.kind == FieldKind::Url {
                MAX_URL_VALUE
            } else {
                MAX_TEXT_VALUE
            };
            let n = s.chars().count();
            if n > max {
                return Err(Error::Invalid(format!(
                    "The value of \"{name}\" can be at most {max} characters (this one has {n})."
                )));
            }
            Ok((!s.is_empty()).then(|| Value::String(s.to_string())))
        }
        FieldKind::Number => {
            let parsed = match value {
                Value::Number(n) => n.as_f64(),
                Value::String(s) if s.trim().is_empty() => return Ok(None),
                Value::String(s) => s.trim().parse::<f64>().ok(),
                _ => None,
            };
            match parsed.and_then(number) {
                Some(v) => Ok(Some(v)),
                None => wrong("a finite number, like 12 or 3.5"),
            }
        }
        FieldKind::Date => {
            let Some(s) = value.as_str() else {
                return wrong("a date \"YYYY-MM-DD\"");
            };
            Ok(dates::parse(name, s)?.map(Value::String))
        }
        FieldKind::Checkbox => match value {
            Value::Bool(b) => Ok(Some(Value::from(i64::from(*b)))),
            Value::Number(n) if n.as_i64() == Some(0) || n.as_i64() == Some(1) => {
                Ok(Some(Value::from(n.as_i64().unwrap_or(0))))
            }
            _ => wrong("true or false"),
        },
        FieldKind::Select => {
            let Some(s) = value.as_str() else {
                return wrong("an option (its id or name)");
            };
            if s.trim().is_empty() {
                return Ok(None);
            }
            Ok(Some(Value::String(option_by_key(field, s)?.id.clone())))
        }
        FieldKind::MultiSelect => {
            let keys: Vec<&str> = match value {
                Value::String(s) => vec![s.as_str()],
                Value::Array(items) => {
                    match items.iter().map(Value::as_str).collect::<Option<Vec<_>>>() {
                        Some(keys) => keys,
                        None => return wrong("a list of options (their ids or names)"),
                    }
                }
                _ => return wrong("a list of options (their ids or names)"),
            };
            let mut ids: Vec<String> = Vec::new();
            for key in keys.into_iter().filter(|k| !k.trim().is_empty()) {
                let id = option_by_key(field, key)?.id.clone();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            Ok((!ids.is_empty())
                .then(|| Value::Array(ids.into_iter().map(Value::String).collect())))
        }
    }
}

/// A stored (wire) value as the app sees it, `None` when it is empty or does not fit the field (written by another
/// client): a checkbox as a bool; option ids the field no longer has left out.
fn to_app(kind: FieldKind, options: &[FieldOption], wire: &Value) -> Option<Value> {
    let known = |id: &str| options.iter().any(|o| o.id == id);
    match kind {
        FieldKind::Text | FieldKind::Url => wire
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| Value::String(s.to_string())),
        FieldKind::Number => wire.is_number().then(|| wire.clone()),
        FieldKind::Date => wire
            .as_str()
            .filter(|s| matches!(dates::parse("Date", s), Ok(Some(_))))
            .map(|s| Value::String(s.to_string())),
        FieldKind::Checkbox => match wire {
            Value::Bool(b) => Some(Value::Bool(*b)),
            Value::Number(n) => n.as_f64().map(|f| Value::Bool(f != 0.0)),
            _ => None,
        },
        FieldKind::Select => wire
            .as_str()
            .filter(|id| known(id))
            .map(|id| Value::String(id.to_string())),
        FieldKind::MultiSelect => {
            let mut ids: Vec<Value> = Vec::new();
            for id in wire.as_array()?.iter().filter_map(Value::as_str) {
                if known(id) && !ids.iter().any(|v| v == id) {
                    ids.push(Value::String(id.to_string()));
                }
            }
            (!ids.is_empty()).then_some(Value::Array(ids))
        }
    }
}

/// The values (as the app sees them) of the active fields, by task then field: of one task, or of every task of the
/// board `ws`.
pub(crate) fn values_by_task(
    conn: &Connection,
    ws: &str,
    task: Option<&str>,
) -> Result<HashMap<String, BTreeMap<String, Value>>> {
    let mut stmt = conn.prepare_cached(
        "SELECT v.task_id, v.field_id, v.value, f.kind, f.options
         FROM board_field_values v JOIN board_fields f ON f.id = v.field_id
         WHERE v.workspace_id = ?1 AND (?2 IS NULL OR v.task_id = ?2)
           AND v.deleted = 0 AND f.deleted = 0 AND v.value IS NOT NULL",
    )?;
    let rows = stmt.query_map(params![ws, task], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut parsed: HashMap<String, (FieldKind, Vec<FieldOption>)> = HashMap::new();
    let mut out: HashMap<String, BTreeMap<String, Value>> = HashMap::new();
    for item in rows {
        let (task_id, field_id, value, kind, options) = item?;
        let Ok(kind) = kind.parse::<FieldKind>() else {
            continue;
        };
        let (kind, options) = parsed
            .entry(field_id.clone())
            .or_insert_with(|| (kind, parse_options(&options)));
        let Ok(wire) = serde_json::from_str::<Value>(&value) else {
            continue;
        };
        if let Some(v) = to_app(*kind, options, &wire) {
            out.entry(task_id).or_default().insert(field_id, v);
        }
    }
    Ok(out)
}

/// Writes a task's value of a field (`None` = empty): the row with the deterministic id, inserted or changed only when
/// its value differs.
fn write_value(
    conn: &Connection,
    ws: &str,
    task_id: &str,
    field_id: &str,
    wire: Option<&Value>,
) -> Result<()> {
    let id = field_value_id(ws, task_id, field_id);
    let text = wire.map(Value::to_string);
    let existing: Option<(Option<String>, bool)> = conn
        .prepare_cached("SELECT value, deleted FROM board_field_values WHERE id = ?1")?
        .query_row([&id], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)))
        .optional()?;
    let now = now_ms();
    match existing {
        None if text.is_none() => {}
        None => {
            conn.execute(
                "INSERT INTO board_field_values (id, workspace_id, task_id, field_id, value, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![id, ws, task_id, field_id, text, now],
            )?;
        }
        Some((old, deleted)) => {
            let same = old
                .as_deref()
                .and_then(|o| serde_json::from_str::<Value>(o).ok())
                .as_ref()
                == wire;
            if !same || deleted {
                conn.execute(
                    "UPDATE board_field_values SET value = ?2, deleted = 0, updated_at = ?3 WHERE id = ?1",
                    params![id, text, now],
                )?;
            }
        }
    }
    Ok(())
}

/// Sets a task's value of a custom field (`null` clears it). `value` by kind: a string for text, URL and date
/// (`YYYY-MM-DD`) fields, a number, true/false for a checkbox, an option (id or name) for a select field, a list of
/// options for a multi-select field. Returns the task.
pub fn set_field_value(
    store: &mut Store,
    project: Option<&str>,
    task: &str,
    field: &str,
    value: FieldValue,
) -> Result<Task> {
    let personal = store.workspace_id().to_string();
    let (ws, id) = store.write(|tx| {
        let ws = scope(tx, &personal, project)?;
        let t = tasks::resolve(tx, &ws, task)?;
        let f = resolve(tx, &ws, field)?;
        if f.deleted {
            return Err(Error::Invalid(format!(
                "The field \"{}\" was deleted. Restore it first to fill it in.",
                f.name
            )));
        }
        let wire = to_wire(&f, &value)?;
        write_value(tx, &ws, &t.id, &f.id, wire.as_ref())?;
        Ok((ws, t.id))
    })?;
    tasks::resolve(store.conn(), &ws, &id)
}

/// A field of a task's own board and its wire value, to copy to another board.
pub(crate) type CarriedValue = (Field, Value);

/// The non-empty values of a task's active fields, as stored (wire form), with their fields.
pub(crate) fn values_to_carry(conn: &Connection, task_id: &str) -> Result<Vec<CarriedValue>> {
    let mut stmt = conn.prepare_cached(
        "SELECT v.field_id, v.value FROM board_field_values v JOIN board_fields f ON f.id = v.field_id
         WHERE v.task_id = ?1 AND v.deleted = 0 AND f.deleted = 0 AND v.value IS NOT NULL
         ORDER BY f.sort_key, f.id",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map([task_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (field_id, value) in rows {
        if let Ok(wire) = serde_json::from_str::<Value>(&value) {
            out.push((load(conn, &field_id)?, wire));
        }
    }
    Ok(out)
}

/// The active fields of a board, kept up to date while values are copied into it.
pub(crate) struct TargetFields {
    ws: String,
    fields: Vec<Field>,
}

/// How a field of another board was found on this one.
pub(crate) enum Matched {
    /// The board's own field of the same name and kind.
    Existing(Field),
    /// Created here.
    Created(Field),
    /// Not possible: a field of that name but another kind is here, or the board is full.
    None,
}

impl TargetFields {
    pub(crate) fn of(conn: &Connection, ws: &str) -> Result<Self> {
        Ok(TargetFields {
            ws: ws.to_string(),
            fields: list(conn, ws, false)?,
        })
    }

    /// The field of this board with `source`'s name (case-insensitive) and kind; created (with `source`'s options and
    /// card setting; id `prefer_id` when given and free) when the board has no field of that name.
    pub(crate) fn ensure(
        &mut self,
        conn: &Connection,
        source: &Field,
        prefer_id: Option<&str>,
    ) -> Result<Matched> {
        let k = name_key(&source.name);
        if let Some(f) = self.fields.iter().find(|f| name_key(&f.name) == k) {
            return Ok(if f.kind == source.kind {
                Matched::Existing(f.clone())
            } else {
                Matched::None
            });
        }
        if self.fields.len() >= MAX_FIELDS {
            return Ok(Matched::None);
        }
        let id = match prefer_id {
            Some(id) if !id_taken(conn, "board_fields", id)? => id.to_string(),
            _ => crate::new_id(),
        };
        insert(
            conn,
            &self.ws,
            &id,
            &source.name,
            source.kind,
            &source.options,
            source.show_on_card,
        )?;
        let created = load(conn, &id)?;
        self.fields.push(created.clone());
        Ok(Matched::Created(created))
    }

    /// The id of the option of `field` (of this board) named like `source`'s option `id`, adding it when missing
    /// (`None` when the source has no such option or `field` is full).
    fn option_id(
        &mut self,
        conn: &Connection,
        field_id: &str,
        source: &Field,
        id: &str,
    ) -> Result<Option<String>> {
        let Some(wanted) = source.options.iter().find(|o| o.id == id) else {
            return Ok(None);
        };
        let Some(field) = self.fields.iter_mut().find(|f| f.id == field_id) else {
            return Ok(None);
        };
        let k = name_key(&wanted.name);
        if let Some(o) = field.options.iter().find(|o| name_key(&o.name) == k) {
            return Ok(Some(o.id.clone()));
        }
        if field.options.len() >= MAX_OPTIONS {
            return Ok(None);
        }
        let new_id = if field.options.iter().any(|o| o.id == wanted.id) {
            crate::new_id()
        } else {
            wanted.id.clone()
        };
        field.options.push(FieldOption {
            id: new_id.clone(),
            name: wanted.name.clone(),
            color: wanted.color.clone(),
        });
        conn.execute(
            "UPDATE board_fields SET options = ?2, updated_at = ?3 WHERE id = ?1",
            params![field.id, options_json(&field.options), now_ms()],
        )?;
        Ok(Some(new_id))
    }

    /// Copies values of a task of another board to `task_id` of this one (see [`TargetFields::ensure`]; select
    /// options matched by name, added when missing). A value that already exists here is left alone. Returns how
    /// many it wrote.
    pub(crate) fn carry(
        &mut self,
        conn: &Connection,
        task_id: &str,
        values: &[CarriedValue],
    ) -> Result<usize> {
        let mut written = 0;
        for (source, wire) in values {
            let field = match self.ensure(conn, source, None)? {
                Matched::Existing(f) | Matched::Created(f) => f,
                Matched::None => continue,
            };
            let mapped = match source.kind {
                FieldKind::Select => match wire.as_str() {
                    Some(id) => self
                        .option_id(conn, &field.id, source, id)?
                        .map(Value::String),
                    None => None,
                },
                FieldKind::MultiSelect => {
                    let mut ids: Vec<Value> = Vec::new();
                    for id in wire
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        if let Some(mapped) = self.option_id(conn, &field.id, source, id)? {
                            if !ids.iter().any(|v| *v == mapped) {
                                ids.push(Value::String(mapped));
                            }
                        }
                    }
                    (!ids.is_empty()).then_some(Value::Array(ids))
                }
                _ => to_app(source.kind, &source.options, wire).map(|_| wire.clone()),
            };
            let Some(mapped) = mapped else {
                continue;
            };
            let id = field_value_id(&self.ws, task_id, &field.id);
            if id_taken(conn, "board_field_values", &id)? {
                continue;
            }
            write_value(conn, &self.ws, task_id, &field.id, Some(&mapped))?;
            written += 1;
        }
        Ok(written)
    }
}

fn id_taken(conn: &Connection, table: &str, id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(&format!("SELECT 1 FROM {table} WHERE id = ?1"))?
        .query_row([id], |_| Ok(()))
        .optional()?
        .is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: FieldKind) -> Field {
        Field {
            id: "f".into(),
            name: "Prop".into(),
            kind,
            options: vec![
                FieldOption {
                    id: "o1".into(),
                    name: "High".into(),
                    color: "red".into(),
                },
                FieldOption {
                    id: "o2".into(),
                    name: "Low".into(),
                    color: "green".into(),
                },
            ],
            show_on_card: false,
            sort_key: "V".into(),
            deleted: false,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn values_are_checked_by_kind() {
        use serde_json::json;
        let ok = |kind, v: Value| to_wire(&field(kind), &v).unwrap();
        let err = |kind, v: Value| to_wire(&field(kind), &v).unwrap_err().to_string();
        assert_eq!(ok(FieldKind::Text, json!("  hi ")), Some(json!("hi")));
        assert_eq!(ok(FieldKind::Text, json!("  ")), None);
        assert_eq!(ok(FieldKind::Text, Value::Null), None);
        assert!(err(FieldKind::Text, json!(3)).contains("a string"));
        assert!(err(FieldKind::Text, json!("é".repeat(10_001))).contains("at most 10000"));
        ok(FieldKind::Url, json!("x".repeat(2_048)));
        assert!(err(FieldKind::Url, json!("x".repeat(2_049))).contains("at most 2048"));
        assert_eq!(ok(FieldKind::Number, json!(3.0)), Some(json!(3)));
        assert_eq!(ok(FieldKind::Number, json!(-2.5)), Some(json!(-2.5)));
        assert_eq!(ok(FieldKind::Number, json!(" 12 ")), Some(json!(12)));
        assert!(err(FieldKind::Number, json!("NaN")).contains("finite number"));
        assert!(err(FieldKind::Number, json!("inf")).contains("finite number"));
        assert!(err(FieldKind::Number, json!(true)).contains("finite number"));
        assert_eq!(
            ok(FieldKind::Date, json!("2026-03-14")),
            Some(json!("2026-03-14"))
        );
        assert!(err(FieldKind::Date, json!("2026-02-30")).contains("YYYY-MM-DD"));
        assert_eq!(ok(FieldKind::Checkbox, json!(true)), Some(json!(1)));
        assert_eq!(ok(FieldKind::Checkbox, json!(false)), Some(json!(0)));
        assert!(err(FieldKind::Checkbox, json!("yes")).contains("true or false"));
        assert_eq!(ok(FieldKind::Select, json!("high")), Some(json!("o1")));
        assert_eq!(ok(FieldKind::Select, json!("o2")), Some(json!("o2")));
        let e = err(FieldKind::Select, json!("Urgent"));
        assert!(
            e.contains("not an option") && e.contains("High, Low"),
            "{e}"
        );
        assert_eq!(
            ok(FieldKind::MultiSelect, json!(["Low", "o1", "low"])),
            Some(json!(["o2", "o1"]))
        );
        assert_eq!(ok(FieldKind::MultiSelect, json!([])), None);
        assert!(err(FieldKind::MultiSelect, json!([1])).contains("list of options"));
    }

    #[test]
    fn stored_values_are_read_for_the_app() {
        use serde_json::json;
        let f = field(FieldKind::MultiSelect);
        let read = |kind, v: Value| to_app(kind, &f.options, &v);
        assert_eq!(read(FieldKind::Checkbox, json!(0)), Some(json!(false)));
        assert_eq!(read(FieldKind::Checkbox, json!(1)), Some(json!(true)));
        assert_eq!(
            read(FieldKind::Select, json!("gone")),
            None,
            "stale option ids are dropped"
        );
        assert_eq!(
            read(FieldKind::MultiSelect, json!(["gone", "o2"])),
            Some(json!(["o2"]))
        );
        assert_eq!(read(FieldKind::MultiSelect, json!(["gone"])), None);
        assert_eq!(
            read(FieldKind::Number, json!("12")),
            None,
            "a value that does not fit the kind"
        );
        assert_eq!(read(FieldKind::Date, json!("someday")), None);
    }

    #[test]
    fn options_are_checked() {
        let input = |name: &str| FieldOptionInput {
            name: name.into(),
            ..Default::default()
        };
        let opts = valid_options(FieldKind::Select, &[input(" High "), input("Low")]).unwrap();
        assert_eq!(opts[0].name, "High");
        assert_eq!(
            (opts[0].color.as_str(), opts[1].color.as_str()),
            ("pencil", "blue")
        );
        assert_ne!(opts[0].id, opts[1].id);
        let e = valid_options(FieldKind::Select, &[input("High"), input("high")]).unwrap_err();
        assert!(e.to_string().contains("two options called"), "{e}");
        let e = valid_options(FieldKind::Select, &[input(" ")]).unwrap_err();
        assert!(e.to_string().contains("needs a name"), "{e}");
        let many: Vec<_> = (0..=MAX_OPTIONS).map(|i| input(&format!("o{i}"))).collect();
        assert!(valid_options(FieldKind::MultiSelect, &many).is_err());
        let e = valid_options(FieldKind::Text, &[input("x")]).unwrap_err();
        assert!(
            e.to_string().contains("Only select and multi-select"),
            "{e}"
        );
        let bad = FieldOptionInput {
            color: Some("purple".into()),
            ..input("x")
        };
        assert!(valid_options(FieldKind::Select, &[bad]).is_err());
        assert_eq!(
            "Multi-Select".parse::<FieldKind>().unwrap(),
            FieldKind::MultiSelect
        );
        assert!("rating"
            .parse::<FieldKind>()
            .unwrap_err()
            .to_string()
            .contains("multi_select"));
    }
}
