//! What Claude draws (D110): a diagram laid out from nodes and edges ([`diagram`]), elements placed by coordinates
//! ([`draw`]), one element changed ([`edit`]), elements erased ([`erase`]). Each reads the drawing and writes in one
//! transaction, and every element it writes goes through the same checks as the app's own changes
//! ([`super::apply_elements`]). Core makes the new elements' ids, their sort keys (on top of what is there) and their
//! rough.js seeds; elements can be named by id or, when it is unique, by their exact text (D2).

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

use super::describe::quoted;
use super::elements::{check, list_live, write_changes};
use super::layout::{self, Bounds};
use super::records::{load, resolve};
use super::{
    AppliedChanges, DiagramInput, DiagramNode, DrawEnd, DrawSpec, Drawing, Element, ElementEdit,
    ElementInput, ElementKind, FILLS, INKS, SHAPES,
};
use crate::text::name_key;
use crate::{now_ms, sortkey, Error, Result, Store};

/// Most nodes in one diagram.
pub const MAX_DIAGRAM_NODES: usize = 500;
/// Most edges in one diagram.
pub const MAX_DIAGRAM_EDGES: usize = 2_000;

/// Room between a drawing's content and a diagram added beside it, in px.
const BESIDE: f64 = 160.0;
/// The gaps of a diagram's layout: between the nodes of a layer, and between layers (more for edge labels).
const NODE_GAP_TB: f64 = 60.0;
const NODE_GAP_LR: f64 = 40.0;
const RANK_GAP_TB: f64 = 80.0;
const RANK_GAP_LR: f64 = 100.0;
const RANK_GAP_LR_MAX: f64 = 320.0;

const DASHES: &[&str] = &["solid", "dashed", "dotted"];
const FONT_SIZES: &[&str] = &["s", "m", "l", "xl"];
const FILL_STYLES: &[&str] = &["solid", "hachure", "cross"];
const ROUTES: &[&str] = &["straight", "elbow"];

/// What [`diagram`] and [`draw`] made.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Drawn {
    /// The drawing after the change.
    pub drawing: Drawing,
    /// The new elements' ids, in the order they were asked for ([`diagram`]: the nodes, then the edges).
    pub ids: Vec<String>,
    /// The box around the new elements (a connector counts by its free ends only).
    pub bounds: Option<Bounds>,
}

fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}

/// `e`, said of one item of a list ("Element 3: …").
fn within(item: &str, e: Error) -> Error {
    match e {
        Error::Invalid(m) => Error::Invalid(format!("{item}: {m}")),
        other => other,
    }
}

/// An option as Claude may write it (trimmed, any case) when it is one of `allowed`; `None` when absent or empty.
fn choice(value: Option<&str>, what: &str, allowed: &[&str]) -> Result<Option<String>> {
    let Some(v) = value
        .map(|v| v.trim().to_lowercase())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    if allowed.contains(&v.as_str()) {
        Ok(Some(v))
    } else {
        Err(invalid(format!(
            "\"{v}\" is not {what}. Use one of: {}.",
            allowed.join(", ")
        )))
    }
}

/// A shape's outline as Claude may name it: one of [`SHAPES`], or a common name for one.
fn outline(name: &str) -> Option<String> {
    let name = name.trim().to_lowercase();
    let name = match name.as_str() {
        "rectangle" | "box" | "square" => "rect",
        "circle" | "oval" => "ellipse",
        "database" => "cylinder",
        "rhombus" | "decision" => "diamond",
        other => other,
    };
    SHAPES.contains(&name).then(|| name.to_string())
}

fn not_a_shape(name: &str) -> Error {
    invalid(format!(
        "\"{}\" is not a shape Workdesk can draw. Use one of: {}.",
        name.trim(),
        SHAPES.join(", ")
    ))
}

/// A rough.js seed: random, from 1 to 2³¹ − 1 (with 0, rough.js would pick a new one at every draw).
fn new_seed() -> u32 {
    let r = getrandom::u32().unwrap_or_else(|_| (now_ms() as u32).wrapping_mul(2_654_435_761));
    r % 0x7fff_ffff + 1
}

/// A box's coordinate or size as stored: whole px.
fn px(v: f64) -> Value {
    json!(v.round() as i64)
}

/// A point's coordinate as stored: hundredths of a px, whole ones as integers.
fn coord(v: f64) -> Value {
    let r = (v * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        json!(r as i64)
    } else {
        json!(r)
    }
}

fn rounded(b: Bounds) -> Bounds {
    Bounds {
        x: b.x.round(),
        y: b.y.round(),
        w: b.w.round(),
        h: b.h.round(),
    }
}

fn box_geometry(b: &Bounds) -> Value {
    json!({ "x": px(b.x), "y": px(b.y), "w": px(b.w), "h": px(b.h), "angle": 0 })
}

/// The colours and options of an element Claude draws or edits, checked.
#[derive(Debug, Default)]
struct Look {
    stroke: Option<String>,
    fill: Option<String>,
    dash: Option<String>,
    font_size: Option<String>,
    fill_style: Option<String>,
}

impl Look {
    fn new(
        stroke: Option<&str>,
        fill: Option<&str>,
        dash: Option<&str>,
        font_size: Option<&str>,
        fill_style: Option<&str>,
    ) -> Result<Look> {
        let fills: Vec<&str> = FILLS.iter().copied().chain(["none"]).collect();
        Ok(Look {
            stroke: choice(stroke, "a stroke colour of a drawing", INKS)?,
            fill: choice(fill, "a fill colour of a drawing", &fills)?,
            dash: choice(dash, "a dash", DASHES)?,
            font_size: choice(font_size, "a font size", FONT_SIZES)?,
            fill_style: choice(fill_style, "a fill style", FILL_STYLES)?,
        })
    }

    fn is_empty(&self) -> bool {
        self.stroke.is_none()
            && self.fill.is_none()
            && self.dash.is_none()
            && self.font_size.is_none()
            && self.fill_style.is_none()
    }

    fn has_fill(&self) -> bool {
        self.fill.is_some() || self.fill_style.is_some()
    }

    fn font_scale(&self) -> f64 {
        layout::font_scale(self.font_size.as_deref().unwrap_or("m"))
    }

    /// The style of a new element of `kind` (with an arrowhead at its end when `arrow`): these colours and options,
    /// and the app's defaults for the rest.
    fn style(&self, kind: ElementKind, arrow: bool) -> Value {
        let mut style = json!({
            "stroke": self.stroke.as_deref().unwrap_or("ink"),
            "roughness": 1,
            "seed": new_seed(),
            "width": "m",
            "dash": self.dash.as_deref().unwrap_or("solid"),
            "font": "hand",
            "fontSize": self.font_size.as_deref().unwrap_or("m"),
        });
        match kind {
            ElementKind::Shape => {
                style["fill"] = json!(self.fill.as_deref().unwrap_or("none"));
                style["fillStyle"] = json!(self.fill_style.as_deref().unwrap_or("solid"));
                style["align"] = json!("center");
            }
            ElementKind::Text => style["align"] = json!("left"),
            ElementKind::Connector => {
                style["start"] = json!("none");
                style["end"] = json!(if arrow { "arrow" } else { "none" });
            }
            ElementKind::Stroke => {}
        }
        style
    }
}

/// Where a connector's end is: on an element's box, or at a free point.
#[derive(Debug, Clone, Copy)]
enum Anchor {
    On(Bounds),
    At(f64, f64),
}

impl Anchor {
    fn center(self) -> (f64, f64) {
        match self {
            Anchor::On(b) => b.center(),
            Anchor::At(x, y) => (x, y),
        }
    }

    /// The end itself: where the line toward `other` leaves the box, or the point.
    fn toward(self, other: (f64, f64)) -> (f64, f64) {
        match self {
            Anchor::On(b) => layout::border_toward(&b, other),
            Anchor::At(x, y) => (x, y),
        }
    }
}

/// A connector's stored points: its two ends. The app computes the path when it draws it (D105); these are what an
/// older or simpler reader draws.
fn ends(from: Anchor, to: Anchor) -> Value {
    let (a, b) = (from.toward(to.center()), to.toward(from.center()));
    json!({ "points": [[coord(a.0), coord(a.1)], [coord(b.0), coord(b.1)]] })
}

/// A new element (its sort key is given when it is written).
fn element(
    kind: ElementKind,
    shape: String,
    geometry: Value,
    style: Value,
    text: String,
    binding: Value,
) -> ElementInput {
    ElementInput {
        id: crate::new_id(),
        kind,
        shape,
        sort_key: String::new(),
        group_id: String::new(),
        geometry,
        style,
        text,
        binding,
        deleted: false,
    }
}

/// `n` ascending sort keys above every key of `existing`, so new elements are drawn on top: a key above the top one
/// followed by evenly spread digits, so they stay short however many there are.
fn keys_on_top(existing: &[Element], n: usize) -> Result<Vec<String>> {
    let top = existing
        .iter()
        .map(|e| e.sort_key.as_str())
        .filter(|k| sortkey::is_valid(k))
        .max();
    let base = sortkey::between(top, None)?;
    Ok(sortkey::spread(n)
        .into_iter()
        .map(|k| format!("{base}{k}"))
        .collect())
}

/// Writes new elements on top of `existing`, in their order, through the app's checks. Returns their ids and the box
/// around them.
fn write_on_top(
    tx: &Transaction<'_>,
    ws: &str,
    drawing_id: &str,
    existing: &[Element],
    mut inputs: Vec<ElementInput>,
) -> Result<(Vec<String>, Option<Bounds>)> {
    let keys = keys_on_top(existing, inputs.len())?;
    for (input, key) in inputs.iter_mut().zip(keys) {
        input.sort_key = key;
    }
    let checked = inputs.iter().map(check).collect::<Result<Vec<_>>>()?;
    write_changes(tx, ws, drawing_id, &checked, &[])?;
    let bounds = inputs
        .iter()
        .filter_map(|e| layout::extent(e.kind, &e.geometry, &e.binding))
        .reduce(Bounds::union);
    Ok((inputs.into_iter().map(|e| e.id).collect(), bounds))
}

/// The drawing to change: it must not be in the trash.
fn live_drawing(conn: &Connection, ws: &str, key: &str) -> Result<Drawing> {
    let d = resolve(conn, ws, key)?;
    if d.deleted {
        return Err(invalid(format!(
            "\"{}\" is in the trash. Restore it before drawing on it.",
            d.title
        )));
    }
    Ok(d)
}

fn reload(store: &Store, id: &str) -> Result<Drawing> {
    load(store.conn(), store.workspace_id(), id)?
        .ok_or_else(|| Error::not_found("drawing", id, Vec::new()))
}

/// An element by id, or by its exact text (case-insensitive, spaces collapsed) when no other element has that text.
fn find_element<'a>(elements: &'a [Element], key: &str) -> Result<&'a Element> {
    let key = key.trim();
    if let Some(e) = elements.iter().find(|e| e.id == key) {
        return Ok(e);
    }
    // Texts are stored in NFC.
    let k = name_key(&key.nfc().collect::<String>());
    let hits: Vec<&Element> = elements
        .iter()
        .filter(|e| !k.is_empty() && name_key(&e.text) == k)
        .collect();
    match hits.as_slice() {
        [e] => Ok(e),
        [] => Err(Error::not_found(
            "element",
            key,
            elements
                .iter()
                .filter(|e| !e.text.trim().is_empty())
                .take(20)
                .map(|e| format!("{} ({})", quoted(&e.text, 40), e.id))
                .collect(),
        )),
        _ => Err(Error::Ambiguous {
            kind: "element",
            query: key.to_string(),
            candidates: hits
                .iter()
                .map(|e| format!("{} {} ({})", e.kind.as_str(), quoted(&e.text, 40), e.id))
                .collect(),
        }),
    }
}

/// The first keys of a list, for an error message.
fn some_of(keys: &[&str]) -> String {
    const SHOWN: usize = 50;
    let mut list = keys
        .iter()
        .take(SHOWN)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    if keys.len() > SHOWN {
        list.push_str(", …");
    }
    list
}

// ----------------------------------------------------------------------------------------------------- diagram

/// A node of a diagram, checked and measured.
struct Node {
    shape: String,
    label: String,
    look: Look,
    size: (f64, f64),
}

fn measured(n: &DiagramNode) -> Result<Node> {
    let named = n
        .shape
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("rect");
    let shape = outline(named).ok_or_else(|| not_a_shape(named))?;
    let label = n.label.clone().unwrap_or_else(|| n.key.trim().to_string());
    let look = Look::new(n.stroke.as_deref(), n.fill.as_deref(), None, None, None)?;
    let size = layout::node_size(&shape, &label);
    Ok(Node {
        shape,
        label,
        look,
        size,
    })
}

/// Draws a diagram given as nodes and edges: each node a shape sized to its label, each edge a connector bound to
/// both nodes, laid out in layers (top to bottom, or left to right) and placed to the right of the drawing's content
/// (at 0, 0 when it is empty), on top of everything. Node keys must be unique and every edge must join two of them.
pub fn diagram(store: &mut Store, drawing: &str, input: DiagramInput) -> Result<Drawn> {
    let direction = input
        .direction
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_uppercase();
    let lr = match direction.as_str() {
        "" | "TB" | "TD" => false,
        "LR" => true,
        other => {
            return Err(invalid(format!(
                "\"{other}\" is not a diagram direction. Use \"TB\" (top to bottom) or \"LR\" (left to right)."
            )))
        }
    };
    if input.nodes.is_empty() {
        return Err(invalid("A diagram needs at least one node."));
    }
    if input.nodes.len() > MAX_DIAGRAM_NODES || input.edges.len() > MAX_DIAGRAM_EDGES {
        return Err(invalid(format!(
            "A diagram can have at most {MAX_DIAGRAM_NODES} nodes and {MAX_DIAGRAM_EDGES} edges. Draw a bigger one \
             in parts."
        )));
    }
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (i, node) in input.nodes.iter().enumerate() {
        let key = node.key.trim();
        if key.is_empty() {
            return Err(invalid(format!(
                "Node {} has no key. Give every node a short key of its own; edges name nodes by it.",
                i + 1
            )));
        }
        if index.insert(key, i).is_some() {
            return Err(invalid(format!(
                "Two nodes have the key \"{key}\"; each node needs its own."
            )));
        }
    }
    let mut links = Vec::with_capacity(input.edges.len());
    for (i, edge) in input.edges.iter().enumerate() {
        let index_of = |key: &str| {
            index.get(key.trim()).copied().ok_or_else(|| {
                let keys: Vec<&str> = input.nodes.iter().map(|n| n.key.trim()).collect();
                invalid(format!(
                    "Edge {} goes from \"{}\" to \"{}\", but no node has the key \"{}\". The node keys are: {}.",
                    i + 1,
                    edge.from.trim(),
                    edge.to.trim(),
                    key.trim(),
                    some_of(&keys)
                ))
            })
        };
        links.push((index_of(&edge.from)?, index_of(&edge.to)?));
    }
    let nodes = input
        .nodes
        .iter()
        .map(|n| measured(n).map_err(|e| within(&format!("Node \"{}\"", n.key.trim()), e)))
        .collect::<Result<Vec<_>>>()?;
    let edges = input
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| -> Result<(String, String)> {
            let route = choice(e.route.as_deref(), "a route", ROUTES)
                .map_err(|err| within(&format!("Edge {}", i + 1), err))?;
            Ok((
                e.label.clone().unwrap_or_default(),
                route.unwrap_or_else(|| "elbow".into()),
            ))
        })
        .collect::<Result<Vec<_>>>()?;

    let labels = edges
        .iter()
        .filter(|(label, _)| !label.trim().is_empty())
        .map(|(label, _)| layout::label_size(label));
    let (node_gap, rank_gap) = if lr {
        let widest = labels.map(|(w, _)| w).fold(0.0, f64::max);
        (
            NODE_GAP_LR,
            (widest + 60.0).clamp(RANK_GAP_LR, RANK_GAP_LR_MAX),
        )
    } else {
        let tallest = labels.map(|(_, h)| h).fold(0.0, f64::max);
        (NODE_GAP_TB, (tallest + 56.0).max(RANK_GAP_TB))
    };
    let sizes: Vec<(f64, f64)> = nodes.iter().map(|n| n.size).collect();
    let corners = layout::layered(&sizes, &links, lr, rank_gap, node_gap);

    let ws = store.workspace_id().to_string();
    let (id, ids, bounds) = store.write(|tx| {
        let d = live_drawing(tx, &ws, drawing)?;
        let existing = list_live(tx, &d.id)?;
        // Beside what the drawing holds, level with its top.
        let (ox, oy) = layout::content_bounds(&existing)
            .map_or((0.0, 0.0), |b| ((b.right() + BESIDE).round(), b.y.round()));
        let boxes: Vec<Bounds> = nodes
            .iter()
            .zip(&corners)
            .map(|(n, &(x, y))| {
                rounded(Bounds {
                    x: ox + x,
                    y: oy + y,
                    w: n.size.0,
                    h: n.size.1,
                })
            })
            .collect();
        let mut inputs: Vec<ElementInput> = nodes
            .iter()
            .zip(&boxes)
            .map(|(n, b)| {
                element(
                    ElementKind::Shape,
                    n.shape.clone(),
                    box_geometry(b),
                    n.look.style(ElementKind::Shape, false),
                    n.label.clone(),
                    json!({}),
                )
            })
            .collect();
        for (&(from, to), (label, route)) in links.iter().zip(&edges) {
            let binding = json!({
                "from": { "element": inputs[from].id, "side": "auto" },
                "to": { "element": inputs[to].id, "side": "auto" },
                "route": route,
            });
            inputs.push(element(
                ElementKind::Connector,
                String::new(),
                ends(Anchor::On(boxes[from]), Anchor::On(boxes[to])),
                Look::default().style(ElementKind::Connector, true),
                label.clone(),
                binding,
            ));
        }
        let (ids, bounds) = write_on_top(tx, &ws, &d.id, &existing, inputs)?;
        Ok((d.id, ids, bounds))
    })?;
    Ok(Drawn {
        drawing: reload(store, &id)?,
        ids,
        bounds,
    })
}

// -------------------------------------------------------------------------------------------------------- draw

/// What a [`DrawSpec`] asks for, checked.
enum Planned {
    /// A shape or a text.
    Boxed {
        kind: ElementKind,
        shape: String,
        at: Bounds,
        text: String,
        look: Look,
    },
    /// An arrow or a line.
    Link {
        from: DrawEnd,
        to: DrawEnd,
        text: String,
        look: Look,
        arrow: bool,
        route: String,
    },
}

fn plan(spec: &DrawSpec) -> Result<Planned> {
    let what = spec.kind.trim().to_lowercase();
    let text = spec.text.clone().unwrap_or_default();
    let look = Look::new(
        spec.stroke.as_deref(),
        spec.fill.as_deref(),
        spec.dash.as_deref(),
        spec.font_size.as_deref(),
        spec.fill_style.as_deref(),
    )?;
    if what == "arrow" || what == "line" {
        let a = if what == "arrow" {
            "an arrow"
        } else {
            "a line"
        };
        if spec.x.is_some() || spec.y.is_some() || spec.w.is_some() || spec.h.is_some() {
            return Err(invalid(format!(
                "{a} goes from \"from\" to \"to\"; it has no x, y, w or h."
            )));
        }
        if look.has_fill() {
            return Err(invalid("only shapes have a fill."));
        }
        let (Some(from), Some(to)) = (spec.from.clone(), spec.to.clone()) else {
            return Err(invalid(format!(
                "{a} needs \"from\" and \"to\": each an element's id (or the key of an element drawn in the same \
                 call) or a point [x, y]."
            )));
        };
        let route = choice(spec.route.as_deref(), "a route", ROUTES)?;
        return Ok(Planned::Link {
            from,
            to,
            text,
            look,
            arrow: what == "arrow",
            route: route.unwrap_or_else(|| "straight".into()),
        });
    }
    let (kind, shape) = if what == "text" {
        (ElementKind::Text, String::new())
    } else {
        let shape = outline(&what).ok_or_else(|| {
            invalid(format!(
                "\"{}\" is not something Workdesk can draw. Use a shape ({}), \"text\", \"arrow\" or \"line\".",
                spec.kind.trim(),
                SHAPES.join(", ")
            ))
        })?;
        (ElementKind::Shape, shape)
    };
    if spec.from.is_some() || spec.to.is_some() || spec.route.is_some() {
        return Err(invalid(
            "\"from\", \"to\" and \"route\" are for arrows and lines; a shape or a text is placed by x, y, w and h.",
        ));
    }
    let (Some(x), Some(y)) = (spec.x, spec.y) else {
        return Err(invalid(format!(
            "a {} needs \"x\" and \"y\": its top-left corner, in px.",
            if kind == ElementKind::Text {
                "text"
            } else {
                &shape
            }
        )));
    };
    let (w, h) = if kind == ElementKind::Text {
        if text.trim().is_empty() {
            return Err(invalid("a text needs \"text\"."));
        }
        if look.has_fill() {
            return Err(invalid("only shapes have a fill."));
        }
        layout::text_box(&text, look.font_scale(), spec.w)
    } else {
        layout::node_size(&shape, &text)
    };
    let (w, h) = (spec.w.unwrap_or(w), spec.h.unwrap_or(h));
    if !(w > 0.0 && h > 0.0) {
        return Err(invalid("\"w\" and \"h\" must be more than 0."));
    }
    Ok(Planned::Boxed {
        kind,
        shape,
        at: rounded(Bounds { x, y, w, h }),
        text,
        look,
    })
}

fn not_onto_a_connector() -> Error {
    invalid("arrows and lines join shapes, texts and strokes, not other arrows or lines.")
}

/// Adds elements placed by coordinates: shapes and texts at x, y (sized to their text unless w, h are given), arrows
/// and lines from an element or a point to another. An arrow's end may name an element drawn in the same call by its
/// `key`. The new elements go on top, in the order given.
pub fn draw(store: &mut Store, drawing: &str, specs: Vec<DrawSpec>) -> Result<Drawn> {
    if specs.is_empty() {
        return Err(invalid("Nothing to draw: pass at least one element."));
    }
    let plans = specs
        .iter()
        .enumerate()
        .map(|(i, s)| plan(s).map_err(|e| within(&format!("Element {}", i + 1), e)))
        .collect::<Result<Vec<_>>>()?;
    let mut keys: HashMap<&str, usize> = HashMap::new();
    for (i, s) in specs.iter().enumerate() {
        if let Some(k) = s.key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
            if keys.insert(k, i).is_some() {
                return Err(invalid(format!(
                    "Two elements have the key \"{k}\"; each needs its own."
                )));
            }
        }
    }
    let ws = store.workspace_id().to_string();
    let (id, ids, bounds) = store.write(|tx| {
        let d = live_drawing(tx, &ws, drawing)?;
        let existing = list_live(tx, &d.id)?;
        let mut inputs: Vec<ElementInput> = plans
            .iter()
            .map(|p| match p {
                Planned::Boxed {
                    kind,
                    shape,
                    at,
                    text,
                    look,
                } => element(
                    *kind,
                    shape.clone(),
                    box_geometry(at),
                    look.style(*kind, false),
                    text.clone(),
                    json!({}),
                ),
                Planned::Link {
                    text, look, arrow, ..
                } => element(
                    ElementKind::Connector,
                    String::new(),
                    json!({}),
                    look.style(ElementKind::Connector, *arrow),
                    text.clone(),
                    json!({}),
                ),
            })
            .collect();
        // The ends of the arrows and lines, now that every new element has its id.
        for (i, p) in plans.iter().enumerate() {
            let Planned::Link {
                from, to, route, ..
            } = p
            else {
                continue;
            };
            let end = |end: &DrawEnd| -> Result<(Value, Anchor)> {
                match end {
                    DrawEnd::Point([x, y]) => Ok((
                        json!({ "point": [coord(*x), coord(*y)] }),
                        Anchor::At(*x, *y),
                    )),
                    DrawEnd::Element(name) => {
                        if let Some(&j) = keys.get(name.trim()) {
                            return match &plans[j] {
                                Planned::Boxed { at, .. } => Ok((
                                    json!({ "element": inputs[j].id, "side": "auto" }),
                                    Anchor::On(*at),
                                )),
                                Planned::Link { .. } => Err(not_onto_a_connector()),
                            };
                        }
                        let e = find_element(&existing, name)?;
                        match (e.kind, layout::element_bounds(e)) {
                            (ElementKind::Connector, _) | (_, None) => Err(not_onto_a_connector()),
                            (_, Some(b)) => {
                                Ok((json!({ "element": e.id, "side": "auto" }), Anchor::On(b)))
                            }
                        }
                    }
                }
            };
            let item = format!("Element {}", i + 1);
            let (from_end, a) = end(from).map_err(|e| within(&item, e))?;
            let (to_end, b) = end(to).map_err(|e| within(&item, e))?;
            inputs[i].geometry = ends(a, b);
            inputs[i].binding = json!({ "from": from_end, "to": to_end, "route": route });
        }
        let (ids, bounds) = write_on_top(tx, &ws, &d.id, &existing, inputs)?;
        Ok((d.id, ids, bounds))
    })?;
    Ok(Drawn {
        drawing: reload(store, &id)?,
        ids,
        bounds,
    })
}

// -------------------------------------------------------------------------------------------------------- edit

/// A stroke's points moved so their box starts at (x, y), and stretched to w × h (`None`: as it is).
fn moved_stroke(
    geometry: &Value,
    x: Option<f64>,
    y: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
) -> Result<Value> {
    let b = layout::points_box(geometry)
        .ok_or_else(|| invalid("This stroke has no points to move."))?;
    let (nx, ny) = (x.unwrap_or(b.x), y.unwrap_or(b.y));
    let sx = match w {
        Some(w) if b.w > 0.0 => w / b.w,
        _ => 1.0,
    };
    let sy = match h {
        Some(h) if b.h > 0.0 => h / b.h,
        _ => 1.0,
    };
    let points: Vec<Value> = geometry["points"]
        .as_array()
        .map(|points| {
            points
                .iter()
                .map(|p| {
                    let mut p = p.as_array().cloned().unwrap_or_default();
                    if let (Some(at_x), Some(at_y)) = (
                        p.first().and_then(Value::as_f64),
                        p.get(1).and_then(Value::as_f64),
                    ) {
                        p[0] = coord(nx + (at_x - b.x) * sx);
                        p[1] = coord(ny + (at_y - b.y) * sy);
                    }
                    Value::Array(p)
                })
                .collect()
        })
        .unwrap_or_default();
    let mut g = geometry.clone();
    g["points"] = Value::Array(points);
    Ok(g)
}

/// Changes one element (by id, or by its exact text when unique): its text, colours, options, a connector's route,
/// a shape's or a text's place and size (a text whose words or font size change is fitted to them again, unless a
/// size is given), or a stroke's place and size as a whole. Returns the element as written.
pub fn edit(
    store: &mut Store,
    drawing: &str,
    element: &str,
    patch: ElementEdit,
) -> Result<Element> {
    let ElementEdit {
        text,
        stroke,
        fill,
        dash,
        font_size,
        fill_style,
        route,
        x,
        y,
        w,
        h,
    } = patch;
    let look = Look::new(
        stroke.as_deref(),
        fill.as_deref(),
        dash.as_deref(),
        font_size.as_deref(),
        fill_style.as_deref(),
    )?;
    let route = choice(route.as_deref(), "a route", ROUTES)?;
    let moves = x.is_some() || y.is_some() || w.is_some() || h.is_some();
    if text.is_none() && look.is_empty() && route.is_none() && !moves {
        return Err(invalid(
            "Nothing to change: pass a text, a colour, a position or a size.",
        ));
    }
    if w.is_some_and(|w| w <= 0.0) || h.is_some_and(|h| h <= 0.0) {
        return Err(invalid("\"w\" and \"h\" must be more than 0."));
    }
    let ws = store.workspace_id().to_string();
    let (drawing_id, id) = store.write(|tx| {
        let d = live_drawing(tx, &ws, drawing)?;
        let elements = list_live(tx, &d.id)?;
        let e = find_element(&elements, element)?;
        let kind = e.kind;
        let only = |what: &str, on: &str| {
            invalid(format!(
                "{what} can only be changed on {on}; this element is a {}.",
                kind.as_str()
            ))
        };
        let mut style = if e.style.is_object() {
            e.style.clone()
        } else {
            json!({})
        };
        let mut binding = e.binding.clone();
        let mut geometry = e.geometry.clone();
        let refit = kind == ElementKind::Text
            && (text.is_some() || look.font_size.is_some())
            && w.is_none()
            && h.is_none();
        let text = match text {
            Some(_) if kind == ElementKind::Stroke => {
                return Err(invalid("A freehand stroke has no text."))
            }
            Some(t) => t,
            None => e.text.clone(),
        };
        if let Some(c) = &look.stroke {
            style["stroke"] = json!(c);
        }
        if let Some(c) = &look.fill {
            if kind != ElementKind::Shape {
                return Err(only("A fill", "shapes"));
            }
            style["fill"] = json!(c);
        }
        if let Some(f) = &look.fill_style {
            if kind != ElementKind::Shape {
                return Err(only("A fill style", "shapes"));
            }
            style["fillStyle"] = json!(f);
        }
        if let Some(d) = &look.dash {
            if kind == ElementKind::Text {
                return Err(only("A dash", "shapes, connectors and strokes"));
            }
            style["dash"] = json!(d);
        }
        if let Some(s) = &look.font_size {
            if kind == ElementKind::Stroke {
                return Err(only("A font size", "shapes, connectors and texts"));
            }
            style["fontSize"] = json!(s);
        }
        if let Some(r) = &route {
            if kind != ElementKind::Connector {
                return Err(only("A route", "connectors"));
            }
            if !binding.is_object() {
                binding = json!({});
            }
            binding["route"] = json!(r);
        }
        match kind {
            ElementKind::Shape | ElementKind::Text => {
                if !geometry.is_object() {
                    geometry = json!({});
                }
                for (key, v) in [("x", x), ("y", y), ("w", w), ("h", h)] {
                    if let Some(v) = v {
                        geometry[key] = px(v);
                    }
                }
                if refit {
                    let scale = layout::font_scale(style["fontSize"].as_str().unwrap_or("m"));
                    let (tw, th) = layout::text_box(&text, scale, None);
                    geometry["w"] = px(tw);
                    geometry["h"] = px(th);
                }
            }
            ElementKind::Stroke if moves => geometry = moved_stroke(&geometry, x, y, w, h)?,
            ElementKind::Connector if moves => {
                return Err(invalid(
                    "A connector has no place of its own: it runs between the elements or points it joins. Move \
                     those, or erase it and draw a new one.",
                ))
            }
            _ => {}
        }
        let input = ElementInput {
            id: e.id.clone(),
            kind,
            shape: e.shape.clone(),
            sort_key: e.sort_key.clone(),
            group_id: e.group_id.clone(),
            geometry,
            style,
            text,
            binding,
            deleted: false,
        };
        write_changes(tx, &ws, &d.id, &[check(&input)?], &[])?;
        Ok((d.id, input.id))
    })?;
    list_live(store.conn(), &drawing_id)?
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| Error::not_found("element", &id, Vec::new()))
}

// ------------------------------------------------------------------------------------------------------- erase

/// Whether `id` is an element of `drawing_id` erased already.
fn erased_already(conn: &Connection, drawing_id: &str, id: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM drawing_elements WHERE id = ?1 AND drawing_id = ?2 AND deleted = 1",
            params![id, drawing_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Erases elements (each by id, or by its exact text when unique) and the connectors bound to them (D105); an
/// element erased already is left as it is.
pub fn erase(store: &mut Store, drawing: &str, elements: &[String]) -> Result<AppliedChanges> {
    if elements.is_empty() {
        return Err(invalid(
            "Nothing to erase: pass the ids of the elements to erase.",
        ));
    }
    let ws = store.workspace_id().to_string();
    let (id, erased) = store.write(|tx| {
        let d = live_drawing(tx, &ws, drawing)?;
        let live = list_live(tx, &d.id)?;
        let mut ids = Vec::with_capacity(elements.len());
        for key in elements {
            match find_element(&live, key) {
                Ok(e) => ids.push(e.id.clone()),
                Err(e @ Error::NotFound { .. }) => {
                    if !erased_already(tx, &d.id, key.trim())? {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        let erased = write_changes(tx, &ws, &d.id, &[], &ids)?;
        Ok((d.id, erased))
    })?;
    Ok(AppliedChanges {
        drawing: reload(store, &id)?,
        erased,
    })
}
