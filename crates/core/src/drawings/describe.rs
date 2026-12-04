//! [`describe`]: a drawing as text for Claude (D110) — the box its content covers, each shape with its text, place
//! and colours, each connector as "A → B: label", each free text with its place, and the freehand strokes only by
//! their count and extent (their points are never listed).

use std::collections::HashMap;
use std::fmt::Write as _;

use serde_json::Value;

use super::layout::{self, Bounds};
use super::{get_drawing, Drawing, Element, ElementKind};
use crate::text::{collapse_spaces, name_key};
use crate::{Result, Store};

/// Most shapes, connectors and texts listed one by one (each kind).
const MAX_LISTED: usize = 300;
/// Characters of an element's text quoted on its own line …
const TEXT_CHARS: usize = 160;
/// … and when it names the end of a connector.
const NAME_CHARS: usize = 40;

/// A drawing (by id — also in the trash — or exact title) as text, for Claude.
pub fn describe(store: &Store, drawing: &str) -> Result<String> {
    let content = get_drawing(store, drawing)?;
    Ok(render(&content.drawing, &content.elements))
}

/// `text` on one line (whitespace collapsed), cut to `max` characters with "…".
pub(super) fn flat(text: &str, max: usize) -> String {
    let flat = collapse_spaces(text);
    match flat.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", flat[..cut].trim_end()),
        None => flat,
    }
}

/// `text` on one line, cut to `max` characters, in double quotes (inner quotes escaped).
pub(super) fn quoted(text: &str, max: usize) -> String {
    format!(
        "\"{}\"",
        flat(text, max).replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// Whole px.
fn px(v: f64) -> i64 {
    v.round() as i64
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn span(b: &Bounds) -> String {
    format!(
        "x {} to {}, y {} to {}",
        px(b.x),
        px(b.right()),
        px(b.y),
        px(b.bottom())
    )
}

fn style<'a>(e: &'a Element, key: &str) -> Option<&'a str> {
    e.style.get(key)?.as_str()
}

/// What an element is, in a word or two: its outline, "pen stroke", "text", "connector".
fn what(e: &Element) -> String {
    match e.kind {
        ElementKind::Shape => e.shape.clone(),
        ElementKind::Stroke => format!("{} stroke", e.shape),
        other => other.as_str().to_string(),
    }
}

/// Where a shape or a text is: " x=… y=… w=… h=…" (and its angle when it has one).
fn place(e: &Element) -> String {
    let Some(b) = layout::raw_box(&e.geometry) else {
        return String::new();
    };
    let mut out = format!(" x={} y={} w={} h={}", px(b.x), px(b.y), px(b.w), px(b.h));
    if let Some(a) = e.geometry.get("angle").and_then(Value::as_f64) {
        if a != 0.0 {
            let _ = write!(out, " angle={}", (a * 100.0).round() / 100.0);
        }
    }
    out
}

/// The colours of an element other than the defaults (ink, no fill) and what else is worth knowing of its look:
/// " stroke=blue fill=yellow dashed".
fn look(e: &Element) -> String {
    let mut out = String::new();
    if let Some(s) = style(e, "stroke").filter(|s| *s != "ink") {
        let _ = write!(out, " stroke={s}");
    }
    if let Some(f) = style(e, "fill").filter(|f| *f != "none") {
        let _ = write!(out, " fill={f}");
    }
    if let Some(d) = style(e, "dash").filter(|d| *d != "solid") {
        let _ = write!(out, " {d}");
    }
    if e.kind != ElementKind::Stroke {
        if let Some(s) = style(e, "fontSize").filter(|s| *s != "m") {
            let _ = write!(out, " font_size={s}");
        }
    }
    out
}

/// A connector's direction from its arrowheads.
fn arrow(e: &Element) -> &'static str {
    let head = |key| style(e, key).is_some_and(|v| v != "none");
    match (head("start"), head("end")) {
        (false, true) => "→",
        (true, false) => "←",
        (true, true) => "↔",
        (false, false) => "—",
    }
}

/// Shapes and texts in reading order: by the middle of their box from the top, then from the left.
fn by_place(list: &mut [&Element]) {
    list.sort_by_key(|e| {
        layout::raw_box(&e.geometry).map_or((0, 0), |b| (px(b.center().1), px(b.x)))
    });
}

fn more(out: &mut String, count: usize) {
    if count > MAX_LISTED {
        let _ = writeln!(out, "- … and {} more", count - MAX_LISTED);
    }
}

fn render(d: &Drawing, elements: &[Element]) -> String {
    let (mut shapes, mut connectors, mut texts, mut strokes) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for e in elements {
        match e.kind {
            ElementKind::Shape => shapes.push(e),
            ElementKind::Connector => connectors.push(e),
            ElementKind::Text => texts.push(e),
            ElementKind::Stroke => strokes.push(e),
        }
    }
    let mut out = format!("Drawing {} (id {})", quoted(&d.title, usize::MAX), d.id);
    let counts: Vec<String> = [
        (shapes.len(), "shape", "shapes"),
        (connectors.len(), "connector", "connectors"),
        (texts.len(), "text", "texts"),
        (strokes.len(), "freehand stroke", "freehand strokes"),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, one, many)| plural(count, one, many))
    .collect();
    if counts.is_empty() {
        out.push_str(": empty.");
    } else {
        let _ = write!(out, ": {}.", counts.join(", "));
    }
    if d.pinned {
        out.push_str(" Pinned.");
    }
    if d.deleted {
        out.push_str(" In the trash: restore it before changing it.");
    }
    out.push_str(
        "\nCoordinates are px: x grows to the right, y grows downward; a box's x, y is its top-left corner. Colours \
         are given when they are not the default (ink, no fill).\n",
    );
    if let Some(b) = layout::content_bounds(elements) {
        let _ = writeln!(out, "Content: {} ({} × {}).", span(&b), px(b.w), px(b.h));
    }

    if !shapes.is_empty() {
        out.push_str("\nShapes (top to bottom, left to right):\n");
        by_place(&mut shapes);
        for e in shapes.iter().take(MAX_LISTED) {
            let _ = write!(out, "- [{}] {}", e.id, e.shape);
            if !e.text.trim().is_empty() {
                let _ = write!(out, " {}", quoted(&e.text, TEXT_CHARS));
            }
            let _ = writeln!(out, "{}{}", place(e), look(e));
        }
        more(&mut out, shapes.len());
    }

    if !connectors.is_empty() {
        // The ends are named by the text of what they join, or by id when it has none or shares it with another.
        let mut uses: HashMap<String, usize> = HashMap::new();
        for e in elements.iter().filter(|e| !e.text.trim().is_empty()) {
            *uses.entry(name_key(&e.text)).or_default() += 1;
        }
        let by_id: HashMap<&str, &Element> = elements.iter().map(|e| (e.id.as_str(), e)).collect();
        let name = |e: &Element| {
            if e.text.trim().is_empty() {
                format!("{} [{}]", what(e), e.id)
            } else if uses.get(&name_key(&e.text)).is_some_and(|&n| n > 1) {
                format!("{} [{}]", quoted(&e.text, NAME_CHARS), e.id)
            } else {
                quoted(&e.text, NAME_CHARS)
            }
        };
        out.push_str("\nConnectors:\n");
        for e in connectors.iter().take(MAX_LISTED) {
            let mut gone = false;
            let mut end = |which: &str| {
                let bound = e
                    .binding
                    .get(which)
                    .and_then(|end| end.get("element"))
                    .and_then(Value::as_str);
                if let Some(id) = bound {
                    match by_id.get(id) {
                        Some(&other) => name(other),
                        None => {
                            gone = true;
                            format!("[missing {id}]")
                        }
                    }
                } else if let Some((x, y)) = layout::free_end(&e.binding, which) {
                    format!("({}, {})", px(x), px(y))
                } else {
                    gone = true;
                    "?".to_string()
                }
            };
            let (from, to) = (end("from"), end("to"));
            let _ = write!(out, "- [{}] {from} {} {to}", e.id, arrow(e));
            if !e.text.trim().is_empty() {
                let _ = write!(out, ": {}", quoted(&e.text, TEXT_CHARS));
            }
            let route = e.binding.get("route").and_then(Value::as_str);
            let details = format!("{}{}", route.unwrap_or_default(), look(e));
            if !details.trim().is_empty() {
                let _ = write!(out, " ({})", details.trim());
            }
            if gone {
                out.push_str(" — hidden: an element it joins is gone");
            }
            out.push('\n');
        }
        more(&mut out, connectors.len());
    }

    if !texts.is_empty() {
        out.push_str("\nTexts:\n");
        by_place(&mut texts);
        for e in texts.iter().take(MAX_LISTED) {
            let _ = writeln!(
                out,
                "- [{}] {}{}{}",
                e.id,
                quoted(&e.text, TEXT_CHARS),
                place(e),
                look(e)
            );
        }
        more(&mut out, texts.len());
    }

    if !strokes.is_empty() {
        let highlighter = strokes.iter().filter(|e| e.shape == "highlighter").count();
        let _ = write!(
            out,
            "\nFreehand strokes: {} ({} pen, {} highlighter)",
            strokes.len(),
            strokes.len() - highlighter,
            highlighter
        );
        if let Some(b) = strokes
            .iter()
            .filter_map(|e| layout::element_bounds(e))
            .reduce(Bounds::union)
        {
            let _ = write!(out, ", within {}", span(&b));
        }
        out.push_str(".\n");
    }
    out
}
