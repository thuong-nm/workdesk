//! A drawing's elements: reading them, and writing a change ([`apply_elements`]) after checking every element.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;

use super::records::{load, resolve};
use super::{
    AppliedChanges, Element, ElementChanges, ElementInput, ElementKind, ERASED_KEPT_MS, FILLS,
    INKS, MAX_COORDINATE, MAX_ELEMENTS, MAX_GEOMETRY_BYTES, MAX_POINTS, MAX_STYLE_BYTES,
    MAX_TEXT_CHARS, SHAPES, STROKE_TOOLS,
};
use crate::{now_ms, sortkey, Error, Result, Store};

const SELECT: &str =
    "SELECT id, kind, shape, sort_key, group_id, geometry, style, text, binding, created_at, \
     updated_at, deleted FROM drawing_elements";

/// A JSON column as a value; text that is not JSON (never written by core) reads as `{}`.
fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| super::empty_object())
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Element> {
    let kind: String = r.get(1)?;
    Ok(Element {
        id: r.get(0)?,
        // The CHECK of `apply` keeps kinds known; a newer client's kind reads as free text.
        kind: ElementKind::parse(&kind).unwrap_or(ElementKind::Text),
        shape: r.get(2)?,
        sort_key: r.get(3)?,
        group_id: r.get(4)?,
        geometry: json(&r.get::<_, String>(5)?),
        style: json(&r.get::<_, String>(6)?),
        text: r.get(7)?,
        binding: json(&r.get::<_, String>(8)?),
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        deleted: r.get::<_, i64>(11)? != 0,
    })
}

/// A drawing's live elements, bottom first.
pub(crate) fn list_live(conn: &Connection, drawing_id: &str) -> Result<Vec<Element>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE drawing_id = ?1 AND deleted = 0 ORDER BY sort_key, id"
    ))?;
    let rows = stmt.query_map([drawing_id], row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The live elements of a drawing (by id or exact title), bottom first.
pub fn list_elements(store: &Store, drawing: &str) -> Result<Vec<Element>> {
    let d = resolve(store.conn(), store.workspace_id(), drawing)?;
    list_live(store.conn(), &d.id)
}

/// Purges the elements of `drawing_id` erased before `now - ERASED_KEPT_MS` (D107).
pub(crate) fn purge_erased(tx: &Transaction<'_>, drawing_id: &str, now: i64) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM drawing_elements WHERE drawing_id = ?1 AND deleted = 1 AND updated_at < ?2",
        params![drawing_id, now - ERASED_KEPT_MS],
    )?)
}

fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}

/// An element id: what the UI makes (UUID v4) or core makes (UUID v7); 1–64 characters of `A-Za-z0-9_-`.
pub(crate) fn check_id(id: &str, what: &str) -> Result<()> {
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok {
        Ok(())
    } else {
        Err(invalid(format!(
            "\"{id}\" is not a valid {what} id: use 1 to 64 letters, digits, '-' or '_' (a UUID)."
        )))
    }
}

/// A number of geometry: finite and within [`MAX_COORDINATE`].
fn number(v: &Value, what: &str) -> Result<f64> {
    match v.as_f64() {
        Some(n) if n.is_finite() && n.abs() <= MAX_COORDINATE => Ok(n),
        _ => Err(invalid(format!(
            "{what} must be a number between -{MAX_COORDINATE} and {MAX_COORDINATE}."
        ))),
    }
}

fn object<'a>(v: &'a Value, what: &str) -> Result<&'a Map<String, Value>> {
    v.as_object()
        .ok_or_else(|| invalid(format!("{what} must be a JSON object.")))
}

/// `[[x, y, …], …]` with at least `min` points of at least two numbers each.
fn check_points(v: Option<&Value>, min: usize, what: &str) -> Result<()> {
    let points = v
        .and_then(Value::as_array)
        .ok_or_else(|| invalid(format!("{what} needs \"points\": [[x, y], …].")))?;
    if points.len() < min || points.len() > MAX_POINTS {
        return Err(invalid(format!(
            "{what} needs between {min} and {MAX_POINTS} points (it has {}).",
            points.len()
        )));
    }
    for p in points {
        let p = p
            .as_array()
            .filter(|p| (2..=3).contains(&p.len()))
            .ok_or_else(|| {
                invalid(format!(
                    "Each point of {what} is [x, y] or [x, y, pressure]."
                ))
            })?;
        for n in p {
            number(n, "A point's coordinate")?;
        }
    }
    Ok(())
}

fn check_geometry(kind: ElementKind, geometry: &Value) -> Result<String> {
    let g = object(geometry, "An element's geometry")?;
    match kind {
        ElementKind::Shape | ElementKind::Text => {
            for key in ["x", "y", "w", "h"] {
                let v = g.get(key).ok_or_else(|| {
                    invalid(format!(
                        "A {} needs \"x\", \"y\", \"w\" and \"h\" in its geometry.",
                        kind.as_str()
                    ))
                })?;
                let n = number(v, &format!("\"{key}\""))?;
                if (key == "w" || key == "h") && n < 0.0 {
                    return Err(invalid("A width or height can't be negative."));
                }
            }
            if let Some(a) = g.get("angle") {
                number(a, "\"angle\"")?;
            }
        }
        ElementKind::Stroke => check_points(g.get("points"), 1, "A stroke")?,
        ElementKind::Connector => check_points(g.get("points"), 2, "A connector")?,
    }
    let text = geometry.to_string();
    if text.len() > MAX_GEOMETRY_BYTES {
        return Err(invalid(format!(
            "This {} is too big to save (its shape takes over {} KB). Draw it as several strokes.",
            kind.as_str(),
            MAX_GEOMETRY_BYTES / 1024
        )));
    }
    Ok(text)
}

fn check_role(style: &Map<String, Value>, key: &str, allowed: &[&str], none: bool) -> Result<()> {
    match style.get(key) {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(s)) if allowed.contains(&s.as_str()) || (none && s == "none") => Ok(()),
        Some(v) => Err(invalid(format!(
            "{v} is not a {key} colour of a drawing. Use one of: {}{}.",
            allowed.join(", "),
            if none { ", none" } else { "" }
        ))),
    }
}

fn check_style(style: &Value) -> Result<String> {
    let s = object(style, "An element's style")?;
    check_role(s, "stroke", INKS, false)?;
    check_role(s, "fill", FILLS, true)?;
    let text = style.to_string();
    if text.len() > MAX_STYLE_BYTES {
        return Err(invalid(format!(
            "An element's style can be at most {} KB.",
            MAX_STYLE_BYTES / 1024
        )));
    }
    Ok(text)
}

/// One end of a connector: `{"element": id, "side": …}` or `{"point": [x, y]}`. Returns the bound element's id.
fn check_end(end: Option<&Value>, which: &str) -> Result<Option<String>> {
    let Some(end) = end else {
        return Err(invalid(format!(
            "A connector's binding needs \"{which}\": {{\"element\": id}} or {{\"point\": [x, y]}}."
        )));
    };
    let e = object(end, &format!("A connector's \"{which}\""))?;
    if let Some(id) = e.get("element") {
        let id = id
            .as_str()
            .ok_or_else(|| invalid(format!("\"{which}.element\" must be an element id.")))?;
        check_id(id, "element")?;
        if let Some(side) = e.get("side") {
            if !matches!(side.as_str(), Some("n" | "e" | "s" | "w" | "auto")) {
                return Err(invalid(format!(
                    "\"{which}.side\" is one of n, e, s, w, auto."
                )));
            }
        }
        return Ok(Some(id.to_string()));
    }
    let p = e
        .get("point")
        .and_then(Value::as_array)
        .filter(|p| p.len() == 2)
        .ok_or_else(|| {
            invalid(format!(
                "A connector's \"{which}\" is {{\"element\": id}} or {{\"point\": [x, y]}}."
            ))
        })?;
    for n in p {
        number(n, "A point's coordinate")?;
    }
    Ok(None)
}

/// A binding, checked; returns its JSON and the ids of the elements it binds to.
fn check_binding(kind: ElementKind, binding: &Value) -> Result<(String, Vec<String>)> {
    let b = object(binding, "An element's binding")?;
    if kind != ElementKind::Connector {
        if !b.is_empty() {
            return Err(invalid(format!(
                "Only connectors have a binding; a {} has {{}}.",
                kind.as_str()
            )));
        }
        return Ok(("{}".into(), Vec::new()));
    }
    let mut bound = Vec::new();
    bound.extend(check_end(b.get("from"), "from")?);
    bound.extend(check_end(b.get("to"), "to")?);
    if let Some(route) = b.get("route") {
        if !matches!(route.as_str(), Some("straight" | "elbow")) {
            return Err(invalid(
                "A connector's \"route\" is \"straight\" or \"elbow\".",
            ));
        }
    }
    let text = binding.to_string();
    if text.len() > MAX_STYLE_BYTES {
        return Err(invalid("A connector's binding is too big."));
    }
    Ok((text, bound))
}

/// An element's text as stored: NFC, line endings `\n`, other control characters except tab dropped.
pub(crate) fn clean_text(text: &str) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.nfc().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            c if u32::from(c) < 0x20 || c == '\u{7f}' => {}
            c => out.push(c),
        }
    }
    if out.chars().count() > MAX_TEXT_CHARS {
        return Err(invalid(format!(
            "An element's text can be at most {MAX_TEXT_CHARS} characters."
        )));
    }
    Ok(out)
}

/// An element ready to be written.
pub(crate) struct Checked {
    pub id: String,
    pub kind: ElementKind,
    pub shape: String,
    pub sort_key: String,
    pub group_id: String,
    pub geometry: String,
    pub style: String,
    pub text: String,
    pub binding: String,
    pub bound: Vec<String>,
    pub deleted: bool,
}

pub(crate) fn check(input: &ElementInput) -> Result<Checked> {
    check_id(&input.id, "element")?;
    let shape = input.shape.trim().to_string();
    match input.kind {
        ElementKind::Shape if !SHAPES.contains(&shape.as_str()) => {
            return Err(invalid(format!(
                "\"{shape}\" is not a shape Workdesk can draw. Use one of: {}.",
                SHAPES.join(", ")
            )))
        }
        ElementKind::Stroke if !STROKE_TOOLS.contains(&shape.as_str()) => {
            return Err(invalid(format!(
                "A stroke is drawn with one of: {} (not \"{shape}\").",
                STROKE_TOOLS.join(", ")
            )))
        }
        ElementKind::Connector | ElementKind::Text if !shape.is_empty() => {
            return Err(invalid(format!(
                "A {} has no shape; send \"\".",
                input.kind.as_str()
            )))
        }
        _ => {}
    }
    if !sortkey::is_valid(&input.sort_key) {
        return Err(invalid(format!(
            "\"{}\" is not a valid sort key (base-62, no trailing 0).",
            input.sort_key
        )));
    }
    if !input.group_id.is_empty() {
        check_id(&input.group_id, "group")?;
    }
    let (binding, bound) = check_binding(input.kind, &input.binding)?;
    if bound.contains(&input.id) {
        return Err(invalid("A connector can't be bound to itself."));
    }
    Ok(Checked {
        id: input.id.clone(),
        kind: input.kind,
        shape,
        sort_key: input.sort_key.clone(),
        group_id: input.group_id.clone(),
        geometry: check_geometry(input.kind, &input.geometry)?,
        style: check_style(&input.style)?,
        text: clean_text(&input.text)?,
        binding,
        bound,
        deleted: input.deleted,
    })
}

/// The drawing an element id belongs to, if it exists.
fn drawing_of(tx: &Transaction<'_>, id: &str) -> Result<Option<(String, String)>> {
    Ok(tx
        .prepare_cached("SELECT drawing_id, kind FROM drawing_elements WHERE id = ?1")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}

/// Writes checked elements and erasures into `drawing_id` (already resolved, live) and moves the drawing's
/// `updated_at` when a row actually changed: elements sent again unchanged leave the drawing as it was (not edited,
/// nothing to sync). Returns every element erased (the ones asked for and the connectors bound to them).
pub(crate) fn write_changes(
    tx: &Transaction<'_>,
    ws: &str,
    drawing_id: &str,
    upserts: &[Checked],
    erase: &[String],
) -> Result<Vec<String>> {
    let now = now_ms();
    let in_batch: HashSet<&str> = upserts.iter().map(|e| e.id.as_str()).collect();
    // Rows written: an upsert of an unchanged element, or the erasure of an erased one, writes none.
    let mut changed = 0usize;
    for e in upserts {
        match drawing_of(tx, &e.id)? {
            Some((other, _)) if other != drawing_id => {
                return Err(invalid(format!(
                    "Element {} belongs to another drawing; give a new element a new id.",
                    e.id
                )))
            }
            Some((_, kind)) if kind != e.kind.as_str() => {
                return Err(invalid(format!(
                    "Element {} is a {kind}; an element's kind never changes (erase it and draw a new one).",
                    e.id
                )))
            }
            _ => {}
        }
        for b in &e.bound {
            let known = in_batch.contains(b.as_str())
                || matches!(drawing_of(tx, b)?, Some((d, _)) if d == drawing_id);
            if !known {
                return Err(invalid(format!(
                    "Connector {} is bound to {b}, which is not an element of this drawing.",
                    e.id
                )));
            }
        }
        changed += tx.execute(
            "INSERT INTO drawing_elements (id, workspace_id, drawing_id, created_at, updated_at, deleted, kind,
                 shape, sort_key, group_id, geometry, style, text, binding)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT (id) DO UPDATE SET updated_at = excluded.updated_at, deleted = excluded.deleted,
                 shape = excluded.shape, sort_key = excluded.sort_key, group_id = excluded.group_id,
                 geometry = excluded.geometry, style = excluded.style, text = excluded.text,
                 binding = excluded.binding
             WHERE drawing_elements.deleted IS NOT excluded.deleted
                OR drawing_elements.shape IS NOT excluded.shape
                OR drawing_elements.sort_key IS NOT excluded.sort_key
                OR drawing_elements.group_id IS NOT excluded.group_id
                OR drawing_elements.geometry IS NOT excluded.geometry
                OR drawing_elements.style IS NOT excluded.style
                OR drawing_elements.text IS NOT excluded.text
                OR drawing_elements.binding IS NOT excluded.binding",
            params![
                e.id,
                ws,
                drawing_id,
                now,
                i64::from(e.deleted),
                e.kind.as_str(),
                e.shape,
                e.sort_key,
                e.group_id,
                e.geometry,
                e.style,
                e.text,
                e.binding
            ],
        )?;
    }
    // Erase what was asked and, transitively once, the live connectors bound to an erased element.
    let mut erased: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for id in erase {
        check_id(id, "element")?;
        match drawing_of(tx, id)? {
            Some((d, _)) if d == drawing_id => {}
            _ => {
                return Err(Error::not_found(
                    "element",
                    id,
                    vec!["an id from drawings_get".into()],
                ))
            }
        }
        if seen.insert(id.clone()) {
            erased.push(id.clone());
        }
    }
    if !erased.is_empty() {
        let mut stmt = tx.prepare_cached(
            "SELECT id, binding FROM drawing_elements WHERE drawing_id = ?1 AND kind = 'connector' AND deleted = 0",
        )?;
        let connectors: Vec<(String, String)> = stmt
            .query_map([drawing_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let targets: HashSet<String> = erased.iter().cloned().collect();
        for (id, binding) in connectors {
            if seen.contains(&id) {
                continue;
            }
            let b = json(&binding);
            let bound_to_erased = ["from", "to"].iter().any(|end| {
                b.get(end)
                    .and_then(|e| e.get("element"))
                    .and_then(Value::as_str)
                    .is_some_and(|el| targets.contains(el))
            });
            if bound_to_erased {
                seen.insert(id.clone());
                erased.push(id);
            }
        }
        let mut upd = tx.prepare_cached(
            "UPDATE drawing_elements SET deleted = 1, updated_at = ?2 WHERE id = ?1 AND deleted = 0",
        )?;
        for id in &erased {
            changed += upd.execute(params![id, now])?;
        }
    }
    let live: i64 = tx.query_row(
        "SELECT count(*) FROM drawing_elements WHERE drawing_id = ?1 AND deleted = 0",
        [drawing_id],
        |r| r.get(0),
    )?;
    if usize::try_from(live).unwrap_or(usize::MAX) > MAX_ELEMENTS {
        return Err(invalid(format!(
            "A drawing can hold at most {MAX_ELEMENTS} elements. Start a new drawing for the rest."
        )));
    }
    if changed > 0 {
        tx.execute(
            "UPDATE drawings SET updated_at = ?2 WHERE id = ?1",
            params![drawing_id, now],
        )?;
    }
    Ok(erased)
}

/// Writes a change to a drawing's elements in one transaction: all of it, or nothing when an element is invalid.
/// A drawing in the trash can't be changed (restore it first).
pub fn apply_elements(
    store: &mut Store,
    drawing: &str,
    changes: ElementChanges,
) -> Result<AppliedChanges> {
    let checked = changes
        .upserts
        .iter()
        .map(check)
        .collect::<Result<Vec<_>>>()?;
    let mut ids = HashMap::new();
    for e in &checked {
        if ids.insert(e.id.as_str(), ()).is_some() {
            return Err(invalid(format!(
                "Element {} appears twice in one change.",
                e.id
            )));
        }
    }
    let ws = store.workspace_id().to_string();
    let (id, erased) = store.write(|tx| {
        let d = resolve(tx, &ws, drawing)?;
        if d.deleted {
            return Err(invalid(format!(
                "\"{}\" is in the trash. Restore it before drawing on it.",
                d.title
            )));
        }
        let erased = write_changes(tx, &ws, &d.id, &checked, &changes.erase)?;
        Ok((d.id, erased))
    })?;
    let drawing = load(store.conn(), &ws, &id)?
        .ok_or_else(|| Error::not_found("drawing", &id, Vec::new()))?;
    Ok(AppliedChanges { drawing, erased })
}
