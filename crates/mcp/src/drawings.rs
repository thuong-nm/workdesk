//! `drawings_*` tools: the user's drawings (sketches and diagrams on an infinite sheet: shapes, connectors, texts and
//! freehand strokes) and their trash. Claude reads a drawing as text (drawings_get) and draws a diagram from nodes and
//! edges that core lays out (drawings_diagram), or elements at coordinates (drawings_draw), D110. Every tool is a thin
//! call into `workdesk_core::drawings`; this file only shapes parameters and results for Claude. There is no tool that
//! deletes a drawing for good (D60).

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use workdesk_core::drawings::{
    self, DiagramEdge, DiagramInput, DiagramNode, DrawEnd, DrawSpec, Drawing, DrawingFilter,
    DrawingPatch, ElementEdit, NewDrawing,
};
use workdesk_core::text::name_key;
use workdesk_core::{Error, Store};

use crate::output::{BoundsOut, DrawingOut, ElementOut};
use crate::{ToolError, WorkdeskServer};

/// Default and maximum `limit` of drawings_list.
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 200;

/// What a tool that changed a drawing suggests next.
const LOOK_AGAIN: &str =
    "drawings_get shows the drawing as text, with every element's id and place.";

// ---------------------------------------------------------------------------------------------- params

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ListDrawingsParams {
    /// Search text: every word must appear in the title or in the text written on the drawing. Case- and
    /// accent-insensitive ("dang" finds "Đặng"). Omit to list every drawing.
    pub query: Option<String>,
    /// Most drawings to return (default 50, max 200). The result says how many more matched.
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct DrawingParams {
    /// The drawing's id (preferred; from drawings_list) or its exact title (case-insensitive).
    pub drawing: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateDrawingParams {
    /// The drawing's title: one line (at most 500 characters). Default "Untitled drawing".
    pub title: Option<String>,
    /// Pin it, so it is listed first. Default false.
    pub pinned: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateDrawingParams {
    /// The drawing's id (preferred) or its exact title (case-insensitive).
    pub drawing: String,
    /// New title (one line, not empty). Omit to keep it.
    pub title: Option<String>,
    /// true pins the drawing (listed first), false unpins it. Omit to keep it.
    pub pinned: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct NodeParam {
    /// A short key, unique in this diagram; edges name the node by it.
    pub key: String,
    /// The text inside the shape (wrapped by the app). Default: the key.
    pub label: Option<String>,
    /// The shape's outline: rect (default), roundrect (a rounded box), diamond (a decision), ellipse, parallelogram
    /// (input/output), terminator (start/end), cylinder (a database), document, note, actor (a person), cloud, hexagon
    /// or triangle.
    pub shape: Option<String>,
    /// Outline and text colour: ink (default), pencil, blue, green, red or orange.
    pub stroke: Option<String>,
    /// Fill colour: pencil, blue, yellow, green, pink, orange, red, or none (default).
    pub fill: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct EdgeParam {
    /// The key of the node the arrow starts from.
    pub from: String,
    /// The key of the node the arrow points to.
    pub to: String,
    /// Text on the arrow (keep it short). Default none.
    pub label: Option<String>,
    /// "elbow" (default: right-angled segments) or "straight".
    pub route: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct DiagramParams {
    /// The drawing's id (preferred) or its exact title (case-insensitive). drawings_create makes a new one.
    pub drawing: String,
    /// The boxes of the diagram (at least one, at most 500).
    pub nodes: Vec<NodeParam>,
    /// The arrows between nodes, by their keys (at most 2000). Default none.
    pub edges: Option<Vec<EdgeParam>>,
    /// "TB" (default: top to bottom) or "LR" (left to right).
    pub direction: Option<String>,
}

/// One end of an arrow or a line.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub(crate) enum EndParam {
    /// An element's id (from drawings_get), the `key` of an element drawn in the same call, or an element's exact
    /// text when no other element has it. The end stays attached when the element moves.
    Element(String),
    /// A free point [x, y] in px.
    Point([f64; 2]),
}

impl From<EndParam> for DrawEnd {
    fn from(end: EndParam) -> Self {
        match end {
            EndParam::Element(id) => DrawEnd::Element(id),
            EndParam::Point(p) => DrawEnd::Point(p),
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct DrawItem {
    /// What to draw: a shape outline (rect, roundrect, diamond, ellipse, parallelogram, terminator, cylinder,
    /// document, note, actor, cloud, hexagon, triangle), "text", "arrow" or "line" (an arrow without a head).
    #[serde(rename = "type")]
    pub kind: String,
    /// A name for this element within the call, so an arrow of the same call can join it by `from`/`to`.
    pub key: Option<String>,
    /// Shapes and texts: left edge in px (required).
    pub x: Option<f64>,
    /// Shapes and texts: top edge in px, y growing downward (required).
    pub y: Option<f64>,
    /// Shapes and texts: width in px. Default: fitted to the text (a shape at least 140).
    pub w: Option<f64>,
    /// Shapes and texts: height in px. Default: fitted to the text (a shape at least 56).
    pub h: Option<f64>,
    /// Arrows and lines: where they start (required).
    pub from: Option<EndParam>,
    /// Arrows and lines: where they end (required).
    pub to: Option<EndParam>,
    /// The words inside a shape, on an arrow or a line, or of a text (required for a text).
    pub text: Option<String>,
    /// Outline, line and text colour: ink (default), pencil, blue, green, red or orange.
    pub stroke: Option<String>,
    /// Shapes only: fill colour pencil, blue, yellow, green, pink, orange, red, or none (default).
    pub fill: Option<String>,
    /// Arrows and lines: "straight" (default) or "elbow".
    pub route: Option<String>,
    /// "solid" (default), "dashed" or "dotted".
    pub dash: Option<String>,
    /// Size of the text: "s", "m" (default), "l" or "xl".
    pub font_size: Option<String>,
    /// Shapes with a fill: "solid" (default), "hachure" or "cross" (sketchy hatching).
    pub fill_style: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct DrawParams {
    /// The drawing's id (preferred) or its exact title (case-insensitive).
    pub drawing: String,
    /// The elements to add, drawn on top in this order.
    pub elements: Vec<DrawItem>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct EditParams {
    /// The drawing's id (preferred) or its exact title (case-insensitive).
    pub drawing: String,
    /// The element's id (from drawings_get), or its exact text when no other element has it.
    pub element: String,
    /// New text inside a shape, on a connector, or of a text ("" removes it). Omit to keep it.
    pub text: Option<String>,
    /// New outline, line or text colour: ink, pencil, blue, green, red or orange.
    pub stroke: Option<String>,
    /// Shapes only: new fill colour pencil, blue, yellow, green, pink, orange, red, or none.
    pub fill: Option<String>,
    /// "solid", "dashed" or "dotted".
    pub dash: Option<String>,
    /// Size of the text: "s", "m", "l" or "xl".
    pub font_size: Option<String>,
    /// Shapes only: "solid", "hachure" or "cross".
    pub fill_style: Option<String>,
    /// Connectors only: "straight" or "elbow".
    pub route: Option<String>,
    /// New left edge in px (shapes, texts, freehand strokes).
    pub x: Option<f64>,
    /// New top edge in px, y growing downward (shapes, texts, freehand strokes).
    pub y: Option<f64>,
    /// New width in px (shapes, texts, freehand strokes).
    pub w: Option<f64>,
    /// New height in px (shapes, texts, freehand strokes).
    pub h: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct EraseParams {
    /// The drawing's id (preferred) or its exact title (case-insensitive).
    pub drawing: String,
    /// The elements to erase: ids from drawings_get (or exact texts, when unique).
    pub elements: Vec<String>,
}

// ----------------------------------------------------------------------------------------------- tools

#[tool_router(router = drawings_router, vis = "pub(crate)")]
impl WorkdeskServer {
    #[tool(
        description = "List or search the user's drawings (sketches and diagrams on an infinite sheet): pinned \
                       first, then the most recently changed. `query` keeps the drawings whose title or text (the \
                       words in their shapes, arrows and text boxes) contains every word of it, ignoring case and \
                       accents. Returns each drawing's id, title, whether it is pinned, how many elements it holds \
                       and when it last changed (UTC); drawings_get reads one. Returns at most `limit` drawings \
                       (default 50, max 200) and says how many matched and were omitted. Drawings in the trash are \
                       not included (see drawings_list_trash).",
        annotations(read_only_hint = true)
    )]
    async fn drawings_list(&self, Parameters(p): Parameters<ListDrawingsParams>) -> CallToolResult {
        self.run(move |s| {
            let limit = p
                .limit
                .map_or(DEFAULT_LIMIT, |l| (l as usize).clamp(1, MAX_LIMIT));
            let matched = drawings::list_drawings(
                s,
                &DrawingFilter {
                    text: p.query,
                    limit: None,
                },
            )?;
            let listed: Vec<DrawingOut> = matched.iter().take(limit).map(DrawingOut::from).collect();
            let omitted = matched.len() - listed.len();
            let mut out = json!({
                "matched": matched.len(),
                "returned": listed.len(),
                "omitted": omitted,
                "drawings": listed,
            });
            if omitted > 0 {
                out["note"] = json!(format!(
                    "{omitted} more drawing(s) matched. Narrow the query or raise `limit` (max {MAX_LIMIT})."
                ));
            }
            Ok(out)
        })
        .await
    }

    #[tool(
        description = "Read a drawing as text. Call this before changing a drawing: it tells where things are and \
                       gives the element ids the other tools take. It lists the box the content covers; every \
                       shape with its id, outline, text, x/y/w/h and colours; every connector (arrow or line) as \
                       `A → B: label`, naming the shapes it joins by their text (or id), with its route; every free \
                       text with its place; and the freehand strokes only as a count and the box they cover. \
                       Coordinates are px on an infinite sheet: x grows to the right, y grows DOWNWARD, and a box's \
                       x/y is its top-left corner. The drawing can be given by id or exact title; drawings in the \
                       trash can be read too.",
        annotations(read_only_hint = true)
    )]
    async fn drawings_get(&self, Parameters(p): Parameters<DrawingParams>) -> CallToolResult {
        self.run_text(move |s| {
            let d = resolve_drawing_any(s, &p.drawing)?;
            let mut text = drawings::describe(s, &d.id)?;
            text.push_str(if d.deleted {
                "\ndrawings_restore takes it out of the trash."
            } else {
                "\nTo change it: drawings_diagram adds a laid-out diagram, drawings_draw adds elements at \
                 coordinates, drawings_edit changes one element, drawings_erase removes elements."
            });
            Ok(text)
        })
        .await
    }

    #[tool(
        description = "Create an empty drawing (an infinite sheet). `title` is one line (default \"Untitled \
                       drawing\"); `pinned` lists it first (default false). Returns the new drawing with its id. \
                       Then add content with drawings_diagram (a diagram from nodes and edges, laid out for you) or \
                       drawings_draw (elements at coordinates you choose)."
    )]
    async fn drawings_create(
        &self,
        Parameters(p): Parameters<CreateDrawingParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            let d = drawings::create_drawing(
                s,
                NewDrawing {
                    title: p.title,
                    pinned: p.pinned,
                },
            )?;
            Ok(DrawingOut::from(&d))
        })
        .await
    }

    #[tool(
        description = "Rename a drawing (`title`, one line) or pin / unpin it (`pinned`). Only the fields you pass \
                       change. Returns the drawing. Its content is changed with drawings_diagram, drawings_draw, \
                       drawings_edit and drawings_erase."
    )]
    async fn drawings_update(
        &self,
        Parameters(p): Parameters<UpdateDrawingParams>,
    ) -> CallToolResult {
        self.run(move |s| {
            if p.title.is_none() && p.pinned.is_none() {
                return Err(ToolError::new(
                    "Nothing to change: pass `title` or `pinned`. The content is changed with drawings_diagram, \
                     drawings_draw, drawings_edit and drawings_erase.",
                ));
            }
            let d = drawings::update_drawing(
                s,
                &p.drawing,
                DrawingPatch {
                    title: p.title,
                    pinned: p.pinned,
                },
            )?;
            Ok(DrawingOut::from(&d))
        })
        .await
    }

    #[tool(
        description = "Draw a diagram (flowchart, architecture, process, tree, state machine …) from nodes and \
                       edges: Workdesk lays it out in layers, top to bottom (`direction` \"TB\", the default) or \
                       left to right (\"LR\"), sizes each shape to its label, and places the whole diagram to the \
                       right of what the drawing already holds (from x 0, y 0 on an empty drawing). Each node is a \
                       shape: `key` (unique; edges use it), `label` (its text; default the key), `shape` (rect by \
                       default; roundrect, diamond for a decision, ellipse, parallelogram for input/output, \
                       terminator for start/end, cylinder for a database, document, note, actor for a person, \
                       cloud, hexagon, triangle), `stroke` and `fill`. Each edge is an arrow from one node's key to \
                       another's, with an optional `label` and `route` (\"elbow\", the default, or \"straight\"); \
                       arrows stay attached when the user moves the shapes. Colours are palette roles that follow \
                       the app's theme: stroke (outline and text) ink (default), pencil, blue, green, red, orange; \
                       fill pencil, blue, yellow, green, pink, orange, red, or none (default). Returns the id of \
                       each node (with its key) and edge, and the box the diagram covers. To add a node to a \
                       diagram already drawn, use drawings_draw with ids from drawings_get."
    )]
    async fn drawings_diagram(&self, Parameters(p): Parameters<DiagramParams>) -> CallToolResult {
        self.run(move |s| {
            let keys: Vec<String> = p.nodes.iter().map(|n| n.key.trim().to_string()).collect();
            let edges = p.edges.unwrap_or_default();
            let ends: Vec<(String, String)> = edges
                .iter()
                .map(|e| (e.from.trim().to_string(), e.to.trim().to_string()))
                .collect();
            let input = DiagramInput {
                nodes: p
                    .nodes
                    .into_iter()
                    .map(|n| DiagramNode {
                        key: n.key,
                        label: n.label,
                        shape: n.shape,
                        stroke: n.stroke,
                        fill: n.fill,
                    })
                    .collect(),
                edges: edges
                    .into_iter()
                    .map(|e| DiagramEdge {
                        from: e.from,
                        to: e.to,
                        label: e.label,
                        route: e.route,
                    })
                    .collect(),
                direction: p.direction,
            };
            let drawn = drawings::diagram(s, &p.drawing, input)?;
            let (node_ids, edge_ids) = drawn.ids.split_at(keys.len().min(drawn.ids.len()));
            Ok(json!({
                "drawing": DrawingOut::from(&drawn.drawing),
                "nodes": keys
                    .iter()
                    .zip(node_ids)
                    .map(|(key, id)| json!({ "key": key, "id": id }))
                    .collect::<Vec<_>>(),
                "edges": ends
                    .iter()
                    .zip(edge_ids)
                    .map(|((from, to), id)| json!({ "from": from, "to": to, "id": id }))
                    .collect::<Vec<_>>(),
                "bounds": drawn.bounds.as_ref().map(BoundsOut::from),
                "hint": LOOK_AGAIN,
            }))
        })
        .await
    }

    #[tool(
        description = "Add elements to a drawing at coordinates you choose (call drawings_get first to see where \
                       things are and to get element ids). Coordinates are px: x grows to the right, y grows \
                       DOWNWARD, and a box's x/y is its top-left corner. Each element has a `type`: a shape outline \
                       (rect, roundrect, diamond, ellipse, parallelogram, terminator, cylinder, document, note, actor, \
                       cloud, hexagon, triangle) or \"text\", placed by `x`, `y` and optionally `w`, `h` (default: \
                       fitted to the text; a shape at least 140×56); or \"arrow\" / \"line\" (no arrowhead), which \
                       go `from` → `to`, each end being an element's id, the `key` of an element drawn in the same \
                       call, or a free point [x, y]; an end bound to an element stays attached when it moves. `text` \
                       is the words inside a shape, on an arrow, or of a text. Colours are palette roles that follow \
                       the app's theme: `stroke` (outline, line and text) ink (default), pencil, blue, green, red, \
                       orange; `fill` (shapes only) pencil, blue, yellow, green, pink, orange, red, or none \
                       (default). Optional: `dash` (solid, dashed, dotted), `font_size` (s, m, l, xl), `fill_style` \
                       (solid, hachure, cross), `route` for arrows (straight, the default, or elbow). New elements \
                       go on top, in the order given. Returns their ids (with your keys) and the box they cover. For \
                       a whole diagram, drawings_diagram lays it out for you."
    )]
    async fn drawings_draw(&self, Parameters(p): Parameters<DrawParams>) -> CallToolResult {
        self.run(move |s| {
            let made: Vec<(String, Option<String>)> = p
                .elements
                .iter()
                .map(|e| (e.kind.trim().to_lowercase(), e.key.clone()))
                .collect();
            let specs = p
                .elements
                .into_iter()
                .map(|e| DrawSpec {
                    kind: e.kind,
                    key: e.key,
                    x: e.x,
                    y: e.y,
                    w: e.w,
                    h: e.h,
                    from: e.from.map(DrawEnd::from),
                    to: e.to.map(DrawEnd::from),
                    text: e.text,
                    stroke: e.stroke,
                    fill: e.fill,
                    route: e.route,
                    dash: e.dash,
                    font_size: e.font_size,
                    fill_style: e.fill_style,
                })
                .collect();
            let drawn = drawings::draw(s, &p.drawing, specs)?;
            let created: Vec<_> = made
                .iter()
                .zip(&drawn.ids)
                .map(|((kind, key), id)| {
                    let mut out = json!({ "type": kind, "id": id });
                    if let Some(key) = key {
                        out["key"] = json!(key);
                    }
                    out
                })
                .collect();
            Ok(json!({
                "drawing": DrawingOut::from(&drawn.drawing),
                "created": created,
                "bounds": drawn.bounds.as_ref().map(BoundsOut::from),
                "hint": LOOK_AGAIN,
            }))
        })
        .await
    }

    #[tool(
        description = "Change one element of a drawing; only what you pass changes. The element is given by its id \
                       from drawings_get (or its exact text, when no other element has it). You can change its \
                       `text`, colours (`stroke`: ink, pencil, blue, green, red, orange; `fill`, shapes only: \
                       pencil, blue, yellow, green, pink, orange, red, none), `dash`, `font_size`, `fill_style`, a \
                       connector's `route`, or its place and size: `x`, `y`, `w`, `h` in px (y grows downward; a \
                       box's x/y is its top-left corner; a freehand stroke is moved or stretched as a whole; a text \
                       whose words change is fitted to them unless you give a size). Connectors have no place of \
                       their own: they follow the shapes they join. Returns the element as it now is."
    )]
    async fn drawings_edit(&self, Parameters(p): Parameters<EditParams>) -> CallToolResult {
        self.run(move |s| {
            let e = drawings::edit(
                s,
                &p.drawing,
                &p.element,
                ElementEdit {
                    text: p.text,
                    stroke: p.stroke,
                    fill: p.fill,
                    dash: p.dash,
                    font_size: p.font_size,
                    fill_style: p.fill_style,
                    route: p.route,
                    x: p.x,
                    y: p.y,
                    w: p.w,
                    h: p.h,
                },
            )?;
            Ok(json!({ "element": ElementOut::from(&e) }))
        })
        .await
    }

    #[tool(
        description = "Erase elements from a drawing, each by its id from drawings_get (or its exact text, when \
                       unique). Erasing a shape or a text also erases the arrows attached to it. No tool brings \
                       erased elements back, so erase only what the user asked to remove (to start over, \
                       drawings_delete moves the whole drawing to the trash instead). Returns the ids erased, the \
                       attached arrows included."
    )]
    async fn drawings_erase(&self, Parameters(p): Parameters<EraseParams>) -> CallToolResult {
        self.run(move |s| {
            let applied = drawings::erase(s, &p.drawing, &p.elements)?;
            Ok(json!({
                "erased": applied.erased,
                "drawing": DrawingOut::from(&applied.drawing),
            }))
        })
        .await
    }

    #[tool(
        description = "Delete a drawing by moving it to the trash (drawings_restore brings it back). Returns the \
                       trashed drawing."
    )]
    async fn drawings_delete(&self, Parameters(p): Parameters<DrawingParams>) -> CallToolResult {
        self.run(move |s| {
            let d = drawings::delete_drawing(s, &p.drawing)?;
            Ok(json!({
                "moved_to_trash": DrawingOut::from(&d),
                "hint": "drawings_restore brings it back.",
            }))
        })
        .await
    }

    #[tool(
        description = "Take a drawing out of the trash. The drawing can be given by id or exact title (see \
                       drawings_list_trash). Returns the restored drawing."
    )]
    async fn drawings_restore(&self, Parameters(p): Parameters<DrawingParams>) -> CallToolResult {
        self.run(move |s| {
            let found = resolve_drawing_any(s, &p.drawing)?;
            let d = drawings::restore_drawing(s, &found.id)?;
            Ok(json!({ "restored": DrawingOut::from(&d) }))
        })
        .await
    }

    #[tool(
        description = "List the drawings in the trash, most recently deleted first (updated_at is when they were \
                       deleted). Same fields as drawings_list. drawings_restore brings one back.",
        annotations(read_only_hint = true)
    )]
    async fn drawings_list_trash(&self) -> CallToolResult {
        self.run(|s| {
            let listed: Vec<DrawingOut> = drawings::list_drawing_trash(s)?
                .iter()
                .map(DrawingOut::from)
                .collect();
            Ok(json!({ "count": listed.len(), "drawings": listed }))
        })
        .await
    }
}

// --------------------------------------------------------------------------------------------- helpers

/// A drawing by id, or by exact title among live drawings and then among drawings in the trash (core only matches
/// titles of live drawings).
fn resolve_drawing_any(s: &Store, key: &str) -> Result<Drawing, ToolError> {
    let not_found = match drawings::resolve_drawing(s, key) {
        Err(e @ Error::NotFound { .. }) => e,
        other => return other.map_err(Into::into),
    };
    let k = name_key(key);
    let mut hits: Vec<Drawing> = drawings::list_drawing_trash(s)?
        .into_iter()
        .filter(|d| name_key(&d.title) == k)
        .collect();
    match hits.len() {
        0 => Err(not_found.into()),
        1 => Ok(hits.remove(0)),
        n => Err(ToolError::new(format!(
            "\"{}\" matches {n} drawings in the trash: {}. Use the id instead.",
            key.trim(),
            hits.iter()
                .map(|d| format!("\"{}\" ({})", d.title, d.id))
                .collect::<Vec<_>>()
                .join("; ")
        ))),
    }
}
