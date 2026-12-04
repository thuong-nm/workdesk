//! The Drawings module (DECISIONS D103–D110): drawings, each an infinite sheet of elements — freehand strokes,
//! shapes, connectors and text.
//!
//! A drawing is named by a "reference" like a note: its id, or its exact title (case-insensitive, live drawings
//! only). Its elements are rows of their own (`drawing_elements`), written by [`apply_elements`] in one transaction:
//! the UI makes their ids (UUID v4) so it draws at once, and sends whole elements; erasing sets `deleted`, so undo
//! is an ordinary write. Deleting a drawing moves it to the trash ([`delete_drawing`], [`restore_drawing`]); only
//! [`purge_drawing`] and [`empty_drawing_trash`] delete for good, its elements with it. Drawings live in the personal
//! workspace and are synced (entities `drawings` and `drawing_elements`, protocol 5) and found by [`crate::search`].

mod compose;
mod describe;
mod elements;
mod layout;
mod records;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use compose::{diagram, draw, edit, erase, Drawn, MAX_DIAGRAM_EDGES, MAX_DIAGRAM_NODES};
pub use describe::describe;
pub use elements::{apply_elements, list_elements};
pub use layout::{element_bounds, Bounds};
pub use records::{
    create_drawing, delete_drawing, empty_drawing_trash, get_drawing, list_drawing_trash,
    list_drawings, open_drawing, purge_drawing, resolve_drawing, restore_drawing, update_drawing,
};

/// The title a drawing gets when none is given.
pub const UNTITLED: &str = "Untitled drawing";

/// Longest title, in characters.
pub const MAX_TITLE_CHARS: usize = 500;

/// Largest `geometry` of one element, in bytes of JSON (a long freehand stroke). One element's sync record must fit
/// in a push batch with room to spare (D59).
pub const MAX_GEOMETRY_BYTES: usize = 128 * 1024;

/// Largest `style` and `binding` of one element, in bytes of JSON.
pub const MAX_STYLE_BYTES: usize = 4 * 1024;

/// Longest text of one element, in characters.
pub const MAX_TEXT_CHARS: usize = 10_000;

/// Most live (not erased) elements on one drawing.
pub const MAX_ELEMENTS: usize = 10_000;

/// Most points in one stroke or connector.
pub const MAX_POINTS: usize = 20_000;

/// Largest absolute coordinate or size.
pub const MAX_COORDINATE: f64 = 10_000_000.0;

/// Erased elements older than this are purged when their drawing is opened (D107).
pub const ERASED_KEPT_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Colours a stroke, an outline or a text may have (palette roles, D108).
pub const INKS: &[&str] = &["ink", "pencil", "blue", "green", "red", "orange"];

/// Colours a fill or a highlighter may have: the highlighter of a palette role (D108), or `"none"` for a fill.
pub const FILLS: &[&str] = &["pencil", "blue", "yellow", "green", "pink", "orange", "red"];

/// The outlines a shape may have: Excalidraw's three, then draw.io-style ones.
pub const SHAPES: &[&str] = &[
    "rect",
    "diamond",
    "ellipse",
    "roundrect",
    "parallelogram",
    "terminator",
    "cylinder",
    "document",
    "note",
    "actor",
    "cloud",
    "hexagon",
    "triangle",
];

/// The tools a stroke is drawn with.
pub const STROKE_TOOLS: &[&str] = &["pen", "highlighter"];

/// What an element is. It never changes after the element is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ElementKind {
    /// A freehand stroke (`shape` = the tool: `pen` or `highlighter`).
    Stroke,
    /// A closed outline from [`SHAPES`], with optional text inside.
    Shape,
    /// A line or an arrow, its ends bound to elements or free (`binding`).
    Connector,
    /// Free text.
    Text,
}

impl ElementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ElementKind::Stroke => "stroke",
            ElementKind::Shape => "shape",
            ElementKind::Connector => "connector",
            ElementKind::Text => "text",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<ElementKind> {
        match s {
            "stroke" => Some(ElementKind::Stroke),
            "shape" => Some(ElementKind::Shape),
            "connector" => Some(ElementKind::Connector),
            "text" => Some(ElementKind::Text),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Drawing {
    pub id: String,
    /// One line.
    pub title: String,
    /// Pinned drawings are listed first.
    pub pinned: bool,
    pub created_at: i64,
    /// When its title or its elements last changed (pinning doesn't count); when it was trashed or restored.
    pub updated_at: i64,
    /// In the trash.
    pub deleted: bool,
    /// How many live (not erased) elements it has.
    pub element_count: usize,
}

/// One stroke, shape, connector or text of a drawing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    pub id: String,
    pub kind: ElementKind,
    /// A shape's outline ([`SHAPES`]) or a stroke's tool ([`STROKE_TOOLS`]); empty otherwise.
    pub shape: String,
    /// Stacking order: later keys are drawn on top (base-62 fractional key, D8).
    pub sort_key: String,
    /// The group it belongs to; empty = none.
    pub group_id: String,
    /// `{"x","y","w","h","angle"}` for shapes and text, `{"points": [[x, y, pressure], …]}` for strokes and
    /// connectors.
    pub geometry: Value,
    /// Colours (palette roles, [`INKS`] / [`FILLS`]) and the other drawing properties; the UI owns the other keys.
    pub style: Value,
    /// The text inside a shape, on a connector, or of a text element.
    pub text: String,
    /// Connectors: `{"from": end, "to": end, "route": "straight" | "elbow"}`, an end being
    /// `{"element": id, "side": "n" | "e" | "s" | "w" | "auto"}` or `{"point": [x, y]}`; `{}` otherwise.
    pub binding: Value,
    pub created_at: i64,
    pub updated_at: i64,
    /// Erased (undo clears it).
    pub deleted: bool,
}

/// A drawing with its live elements, bottom first.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DrawingContent {
    pub drawing: Drawing,
    pub elements: Vec<Element>,
}

/// A new drawing. Everything is optional: no title = [`UNTITLED`], not pinned.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDrawing {
    pub title: Option<String>,
    pub pinned: Option<bool>,
}

/// A partial update: `None` leaves a field as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawingPatch {
    /// Must not be empty.
    pub title: Option<String>,
    pub pinned: Option<bool>,
}

/// Filters for [`list_drawings`]; empty = every live drawing.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawingFilter {
    /// Words that must all appear in the title or in the drawing's text (accent- and case-insensitive).
    pub text: Option<String>,
    pub limit: Option<usize>,
}

/// An element as written by [`apply_elements`]: the whole element. A new id creates it; a known id replaces its
/// properties (its `kind` must stay the same).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementInput {
    pub id: String,
    pub kind: ElementKind,
    #[serde(default)]
    pub shape: String,
    pub sort_key: String,
    #[serde(default)]
    pub group_id: String,
    #[serde(default = "empty_object")]
    pub geometry: Value,
    #[serde(default = "empty_object")]
    pub style: Value,
    #[serde(default)]
    pub text: String,
    #[serde(default = "empty_object")]
    pub binding: Value,
    /// `true` writes it erased; `false` (the default) brings an erased element back.
    #[serde(default)]
    pub deleted: bool,
}

pub(crate) fn empty_object() -> Value {
    Value::Object(serde_json::Map::new())
}

/// One change to a drawing's elements: elements to write and elements to erase.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementChanges {
    #[serde(default)]
    pub upserts: Vec<ElementInput>,
    /// Ids of elements to erase. Erasing a shape or a text also erases the connectors bound to it (D105).
    #[serde(default)]
    pub erase: Vec<String>,
}

/// What [`apply_elements`] did.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppliedChanges {
    /// The drawing after the change (its `updated_at` moved).
    pub drawing: Drawing,
    /// Every element the change erased: the ones asked for and the connectors bound to them.
    pub erased: Vec<String>,
}

/// A diagram for [`diagram`]: nodes and the edges between them. Core lays it out (D110).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagramInput {
    pub nodes: Vec<DiagramNode>,
    #[serde(default)]
    pub edges: Vec<DiagramEdge>,
    /// `"TB"` (top to bottom, the default) or `"LR"` (left to right).
    pub direction: Option<String>,
}

/// A node of a diagram: a shape with a label.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagramNode {
    /// Unique within the diagram; edges name nodes by it.
    pub key: String,
    /// The text inside; `None` = the key.
    pub label: Option<String>,
    /// One of [`SHAPES`] (or a common name for one: "rectangle", "circle", "database" …); `None` = `rect`.
    pub shape: Option<String>,
    /// Outline and text colour, one of [`INKS`]; `None` = `ink`.
    pub stroke: Option<String>,
    /// One of [`FILLS`] or `"none"`; `None` = none.
    pub fill: Option<String>,
}

/// An edge of a diagram: an arrow from one node to another, bound to both.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagramEdge {
    /// A node's key.
    pub from: String,
    /// A node's key.
    pub to: String,
    /// The text on the arrow.
    pub label: Option<String>,
    /// `"elbow"` (the default) or `"straight"`.
    pub route: Option<String>,
}

/// An element for [`draw`], placed by coordinates (px; y grows downward).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawSpec {
    /// A shape's outline ([`SHAPES`], or a common name for one), `"text"`, `"arrow"` or `"line"`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Names the element within one call, so an arrow drawn in the same call can join it.
    pub key: Option<String>,
    /// Shapes and texts: the top-left corner (required) and the size (default: fitted to the text).
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub w: Option<f64>,
    pub h: Option<f64>,
    /// Arrows and lines: where they start and end (both required).
    pub from: Option<DrawEnd>,
    pub to: Option<DrawEnd>,
    /// The text inside a shape, on an arrow or a line, or of a text.
    pub text: Option<String>,
    /// Outline, line and text colour, one of [`INKS`]; `None` = `ink`.
    pub stroke: Option<String>,
    /// Shapes only: one of [`FILLS`] or `"none"` (the default).
    pub fill: Option<String>,
    /// Arrows and lines: `"straight"` (the default) or `"elbow"`.
    pub route: Option<String>,
    /// `"solid"` (the default), `"dashed"` or `"dotted"`.
    pub dash: Option<String>,
    /// `"s"`, `"m"` (the default), `"l"` or `"xl"`.
    pub font_size: Option<String>,
    /// Shapes only: `"solid"` (the default), `"hachure"` or `"cross"`.
    pub fill_style: Option<String>,
}

/// One end of an arrow or a line drawn by [`draw`].
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum DrawEnd {
    /// The `key` of an element drawn in the same call, or an element of the drawing: its id, or its exact text when
    /// that is unique.
    Element(String),
    /// A free point `[x, y]`.
    Point([f64; 2]),
}

/// A change to one element for [`edit`]: `None` leaves a property as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementEdit {
    /// The text inside a shape, on a connector, or of a text.
    pub text: Option<String>,
    /// One of [`INKS`].
    pub stroke: Option<String>,
    /// Shapes only: one of [`FILLS`] or `"none"`.
    pub fill: Option<String>,
    /// `"solid"`, `"dashed"` or `"dotted"`.
    pub dash: Option<String>,
    /// `"s"`, `"m"`, `"l"` or `"xl"`.
    pub font_size: Option<String>,
    /// Shapes only: `"solid"`, `"hachure"` or `"cross"`.
    pub fill_style: Option<String>,
    /// Connectors only: `"straight"` or `"elbow"`.
    pub route: Option<String>,
    /// The new top-left corner and size of a shape or a text; a freehand stroke is moved and stretched as a whole.
    /// Connectors have none: they follow what they join.
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub w: Option<f64>,
    pub h: Option<f64>,
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_mcp;
