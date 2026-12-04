//! Geometry for what Claude draws (D110): the box an element covers, rough text sizes (the UI wraps text when it
//! draws it, so these only have to leave enough room), and the layered layout of a diagram given as nodes and
//! edges — a small Sugiyama-style layout: cycles broken by a depth-first search, layers by longest path, a few
//! barycenter sweeps to order each layer, then fixed gaps.

use std::collections::VecDeque;

use serde::Serialize;
use serde_json::Value;

use super::{Element, ElementKind};

/// A box on the sheet, in px; y grows downward and (x, y) is the top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Bounds {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// The smallest box holding both.
    pub fn union(self, other: Bounds) -> Bounds {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Bounds {
            x,
            y,
            w: self.right().max(other.right()) - x,
            h: self.bottom().max(other.bottom()) - y,
        }
    }

    fn around(points: impl IntoIterator<Item = (f64, f64)>) -> Option<Bounds> {
        points
            .into_iter()
            .map(|(x, y)| Bounds {
                x,
                y,
                w: 0.0,
                h: 0.0,
            })
            .reduce(Bounds::union)
    }
}

fn number(v: &Value, key: &str) -> Option<f64> {
    v.get(key)?.as_f64()
}

/// The `[x, y]` of a point (a stroke's `[x, y, pressure]` too).
fn point(p: &Value) -> Option<(f64, f64)> {
    let p = p.as_array()?;
    Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?))
}

/// A shape's or a text's `{x, y, w, h}` as stored, ignoring its angle.
pub(crate) fn raw_box(geometry: &Value) -> Option<Bounds> {
    Some(Bounds {
        x: number(geometry, "x")?,
        y: number(geometry, "y")?,
        w: number(geometry, "w")?,
        h: number(geometry, "h")?,
    })
}

/// The box around a stroke's or a connector's points.
pub(crate) fn points_box(geometry: &Value) -> Option<Bounds> {
    Bounds::around(geometry.get("points")?.as_array()?.iter().filter_map(point))
}

/// A connector's end (`"from"` or `"to"`) when it is a free point rather than bound to an element.
pub(crate) fn free_end(binding: &Value, end: &str) -> Option<(f64, f64)> {
    point(binding.get(end)?.get("point")?)
}

/// What an element covers: a shape's or a text's box (a rotated one: the circle around it, whatever unit the angle
/// is in), the points of a stroke, and only the free ends of a connector — a bound end lies on the element it joins,
/// and a connector's stored points may be older than that element's position (D105).
pub(crate) fn extent(kind: ElementKind, geometry: &Value, binding: &Value) -> Option<Bounds> {
    match kind {
        ElementKind::Shape | ElementKind::Text => {
            let b = raw_box(geometry)?;
            match number(geometry, "angle") {
                Some(a) if a != 0.0 => {
                    let (cx, cy) = b.center();
                    let r = b.w.hypot(b.h) / 2.0;
                    Some(Bounds {
                        x: cx - r,
                        y: cy - r,
                        w: 2.0 * r,
                        h: 2.0 * r,
                    })
                }
                _ => Some(b),
            }
        }
        ElementKind::Stroke => points_box(geometry),
        ElementKind::Connector => Bounds::around(
            ["from", "to"]
                .iter()
                .filter_map(|end| free_end(binding, end)),
        ),
    }
}

/// What an element covers on the sheet (see the rules of a connector above); `None` for a connector bound at both
/// ends.
pub fn element_bounds(e: &Element) -> Option<Bounds> {
    extent(e.kind, &e.geometry, &e.binding)
}

/// The box around every element; `None` when nothing is placed.
pub(crate) fn content_bounds(elements: &[Element]) -> Option<Bounds> {
    elements
        .iter()
        .filter_map(element_bounds)
        .reduce(Bounds::union)
}

/// Where the line from the centre of `b` toward `p` leaves `b` (the centre itself when `p` is the centre).
pub(crate) fn border_toward(b: &Bounds, p: (f64, f64)) -> (f64, f64) {
    let (cx, cy) = b.center();
    let (dx, dy) = (p.0 - cx, p.1 - cy);
    let sx = if dx == 0.0 {
        f64::INFINITY
    } else {
        b.w / 2.0 / dx.abs()
    };
    let sy = if dy == 0.0 {
        f64::INFINITY
    } else {
        b.h / 2.0 / dy.abs()
    };
    let s = sx.min(sy);
    if s.is_finite() {
        (cx + dx * s, cy + dy * s)
    } else {
        (cx, cy)
    }
}

// ------------------------------------------------------------------------------------------------ text sizes

/// Average width of a character at font size "m", in px (a wide character — CJK, emoji — counts twice).
const CHAR_W: f64 = 8.0;
/// Height of a line of text at font size "m".
const LINE_H: f64 = 24.0;
/// Characters per line after which a node's label wraps.
pub(crate) const WRAP: usize = 24;

/// How much bigger than "m" a font size (`"s"`, `"m"`, `"l"`, `"xl"`) is.
pub(crate) fn font_scale(size: &str) -> f64 {
    match size {
        "s" => 0.8,
        "l" => 1.4,
        "xl" => 2.0,
        _ => 1.0,
    }
}

fn is_wide(c: char) -> bool {
    matches!(
        u32::from(c),
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1F64F
            | 0x1F900..=0x1F9FF
            | 0x20000..=0x3FFFD
    )
}

/// `text` wrapped at `wrap` columns (`None`: only at its line breaks): how many lines, and the widest in columns. A
/// word longer than a line is cut (CJK text has no spaces).
pub(crate) fn lines(text: &str, wrap: Option<usize>) -> (usize, usize) {
    let max = wrap.unwrap_or(usize::MAX).max(1);
    let (mut count, mut widest) = (0, 0);
    for paragraph in text.lines() {
        let mut line = 0;
        for word in paragraph.split_whitespace() {
            let mut w: usize = word.chars().map(|c| if is_wide(c) { 2 } else { 1 }).sum();
            if line > 0 && line + 1 + w > max {
                count += 1;
                widest = widest.max(line);
                line = 0;
            }
            while w > max {
                count += 1;
                widest = max;
                w -= max;
            }
            line = if line == 0 { w } else { line + 1 + w };
        }
        count += 1;
        widest = widest.max(line);
    }
    (count.max(1), widest)
}

/// The size of `text` at a font scale, wrapped at `wrap` columns.
fn text_size(text: &str, wrap: Option<usize>, scale: f64) -> (f64, f64) {
    let (count, widest) = lines(text, wrap);
    (
        widest as f64 * CHAR_W * scale,
        count as f64 * LINE_H * scale,
    )
}

/// The size of an edge's label (wrapped like a node's).
pub(crate) fn label_size(label: &str) -> (f64, f64) {
    text_size(label, Some(WRAP), 1.0)
}

/// The box of a free text: its lines (wrapped to fit `width` when one is given), with a little room.
pub(crate) fn text_box(text: &str, scale: f64, width: Option<f64>) -> (f64, f64) {
    let wrap = width.map(|w| ((w - 8.0) / (CHAR_W * scale)).floor().max(1.0) as usize);
    let (w, h) = text_size(text, wrap, scale);
    (width.unwrap_or((w + 8.0).ceil()), h.ceil())
}

/// The size of a shape holding `label`: the label wrapped at [`WRAP`] columns and padded, enlarged for outlines
/// whose inside is smaller than their box, and at least 140 × 56. An actor (a stick figure) keeps its own size.
pub(crate) fn node_size(shape: &str, label: &str) -> (f64, f64) {
    let (tw, th) = text_size(label, Some(WRAP), 1.0);
    let (w, h) = (tw + 40.0, th + 28.0);
    let ((fx, fy), (min_w, min_h)) = match shape {
        "actor" => return ((tw + 16.0).max(80.0).ceil(), 120.0),
        "diamond" => ((1.5, 1.6), (160.0, 90.0)),
        "ellipse" | "cloud" => ((1.35, 1.35), (150.0, 64.0)),
        "triangle" => ((1.8, 1.8), (160.0, 110.0)),
        "hexagon" | "parallelogram" => ((1.25, 1.0), (160.0, 56.0)),
        "cylinder" => ((1.0, 1.4), (140.0, 80.0)),
        "document" => ((1.0, 1.25), (140.0, 64.0)),
        _ => ((1.0, 1.0), (140.0, 56.0)),
    };
    ((w * fx).max(min_w).ceil(), (h * fy).max(min_h).ceil())
}

// ---------------------------------------------------------------------------------------------------- layout

/// Barycenter sweeps when ordering the layers (down, up, down, up).
const SWEEPS: usize = 4;

/// Lays out nodes of the given sizes `(w, h)`, joined by `edges` (node indexes; self-loops and repeats allowed), in
/// layers: top to bottom, or left to right when `lr`. `rank_gap` separates the layers and `node_gap` the nodes of a
/// layer. Returns each node's top-left corner; the diagram starts at (0, 0).
pub(crate) fn layered(
    sizes: &[(f64, f64)],
    edges: &[(usize, usize)],
    lr: bool,
    rank_gap: f64,
    node_gap: f64,
) -> Vec<(f64, f64)> {
    let n = sizes.len();
    if n == 0 {
        return Vec::new();
    }
    let dag = acyclic(n, edges);
    let rank = ranks(n, &dag);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); rank.iter().max().map_or(1, |r| r + 1)];
    for (v, &r) in rank.iter().enumerate() {
        layers[r].push(v);
    }
    let mut preds = vec![Vec::new(); n];
    let mut succs = vec![Vec::new(); n];
    for &(u, v) in &dag {
        succs[u].push(v);
        preds[v].push(u);
    }
    order(&mut layers, &preds, &succs, n);

    // Sizes along a layer (`cross`) and across the layers (`main`).
    let (cross, main): (Vec<f64>, Vec<f64>) = sizes
        .iter()
        .map(|&(w, h)| if lr { (h, w) } else { (w, h) })
        .unzip();
    // Centres on the cross axis: each layer packed and centred, then each node pulled toward its neighbours in the
    // layer above (down) or below (up), as far as the gaps allow.
    let mut center = vec![0.0; n];
    let zero = vec![0.0; n];
    for layer in &layers {
        place(layer, &cross, node_gap, &zero, &mut center);
    }
    for down in [true, false, true] {
        let rows: Vec<usize> = if down {
            (1..layers.len()).collect()
        } else {
            (0..layers.len() - 1).rev().collect()
        };
        let near = if down { &preds } else { &succs };
        for r in rows {
            let mut desired = center.clone();
            for &v in &layers[r] {
                if !near[v].is_empty() {
                    desired[v] =
                        near[v].iter().map(|&u| center[u]).sum::<f64>() / near[v].len() as f64;
                }
            }
            place(&layers[r], &cross, node_gap, &desired, &mut center);
        }
    }

    let left = (0..n)
        .map(|v| center[v] - cross[v] / 2.0)
        .fold(f64::INFINITY, f64::min);
    let thick: Vec<f64> = layers
        .iter()
        .map(|l| l.iter().map(|&v| main[v]).fold(0.0, f64::max))
        .collect();
    let mut start = Vec::with_capacity(layers.len());
    let mut at = 0.0;
    for t in &thick {
        start.push(at);
        at += t + rank_gap;
    }
    (0..n)
        .map(|v| {
            let c = center[v] - cross[v] / 2.0 - left;
            let m = start[rank[v]] + (thick[rank[v]] - main[v]) / 2.0;
            if lr {
                (m, c)
            } else {
                (c, m)
            }
        })
        .collect()
}

/// The edges with the ones closing a cycle turned around, so the graph has none: a depth-first search from the
/// sources (then from any node not reached) reverses every edge leading back to a node still on its path.
/// Self-loops are left out.
fn acyclic(n: usize, edges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = vec![Vec::new(); n];
    let mut indegree = vec![0; n];
    for (i, &(u, v)) in edges.iter().enumerate() {
        if u != v {
            out[u].push(i);
            indegree[v] += 1;
        }
    }
    let roots = (0..n)
        .filter(|&v| indegree[v] == 0)
        .chain((0..n).filter(|&v| indegree[v] > 0));
    // 0 = not reached, 1 = on the current path, 2 = done.
    let mut state = vec![0u8; n];
    let mut reversed = vec![false; edges.len()];
    for root in roots {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut path = vec![(root, 0)];
        while let Some(&(u, i)) = path.last() {
            match out[u].get(i) {
                Some(&e) => {
                    if let Some(top) = path.last_mut() {
                        top.1 += 1;
                    }
                    let v = edges[e].1;
                    match state[v] {
                        0 => {
                            state[v] = 1;
                            path.push((v, 0));
                        }
                        1 => reversed[e] = true,
                        _ => {}
                    }
                }
                None => {
                    state[u] = 2;
                    path.pop();
                }
            }
        }
    }
    edges
        .iter()
        .enumerate()
        .filter(|(_, (u, v))| u != v)
        .map(|(i, &(u, v))| if reversed[i] { (v, u) } else { (u, v) })
        .collect()
}

/// Each node's layer in a graph without cycles: the length of the longest path reaching it from a source.
fn ranks(n: usize, dag: &[(usize, usize)]) -> Vec<usize> {
    let mut out = vec![Vec::new(); n];
    let mut indegree = vec![0; n];
    for &(u, v) in dag {
        out[u].push(v);
        indegree[v] += 1;
    }
    let mut queue: VecDeque<usize> = (0..n).filter(|&v| indegree[v] == 0).collect();
    let mut rank = vec![0; n];
    while let Some(u) = queue.pop_front() {
        for &v in &out[u] {
            rank[v] = rank[v].max(rank[u] + 1);
            indegree[v] -= 1;
            if indegree[v] == 0 {
                queue.push_back(v);
            }
        }
    }
    rank
}

/// Orders each layer so fewer edges cross: sweeps down and up, each node moving to the mean place of its neighbours
/// in the layers above (down) or below (up). A place is relative (0 to 1), so a long edge counts too.
fn order(layers: &mut [Vec<usize>], preds: &[Vec<usize>], succs: &[Vec<usize>], n: usize) {
    fn mark(layer: &[usize], place: &mut [f64]) {
        for (i, &v) in layer.iter().enumerate() {
            place[v] = (i as f64 + 0.5) / layer.len() as f64;
        }
    }
    let mut place = vec![0.0; n];
    for layer in layers.iter() {
        mark(layer, &mut place);
    }
    for sweep in 0..SWEEPS {
        let down = sweep % 2 == 0;
        let near = if down { preds } else { succs };
        let rows: Vec<usize> = if down {
            (1..layers.len()).collect()
        } else {
            (0..layers.len().saturating_sub(1)).rev().collect()
        };
        for r in rows {
            let mut keyed: Vec<(f64, usize)> = layers[r]
                .iter()
                .map(|&v| {
                    let b = if near[v].is_empty() {
                        place[v]
                    } else {
                        near[v].iter().map(|&u| place[u]).sum::<f64>() / near[v].len() as f64
                    };
                    (b, v)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            layers[r] = keyed.into_iter().map(|(_, v)| v).collect();
            mark(&layers[r], &mut place);
        }
    }
}

/// Places a layer's nodes in their order, each as near its `desired` centre as the gaps allow, then shifts the
/// whole layer so that, on average, its nodes are where they want to be.
fn place(layer: &[usize], cross: &[f64], gap: f64, desired: &[f64], center: &mut [f64]) {
    if layer.is_empty() {
        return;
    }
    let mut right = f64::NEG_INFINITY;
    for &v in layer {
        let left = (desired[v] - cross[v] / 2.0).max(right + gap);
        center[v] = left + cross[v] / 2.0;
        right = left + cross[v];
    }
    let shift = layer.iter().map(|&v| desired[v] - center[v]).sum::<f64>() / layer.len() as f64;
    for &v in layer {
        center[v] += shift;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f64, f64) = (140.0, 56.0);

    fn overlaps(a: (f64, f64), b: (f64, f64), size: (f64, f64)) -> bool {
        a.0 < b.0 + size.0 && b.0 < a.0 + size.0 && a.1 < b.1 + size.1 && b.1 < a.1 + size.1
    }

    #[test]
    fn a_chain_stands_in_one_column_and_a_fork_spreads_its_layer() {
        // a → b → c, a → d: b and d share a layer; c sits under b.
        let at = layered(&[SIZE; 4], &[(0, 1), (1, 2), (0, 3)], false, 80.0, 60.0);
        let (a, b, c, d) = (at[0], at[1], at[2], at[3]);
        assert_eq!(a.1, 0.0);
        assert_eq!(b.1, d.1);
        assert_eq!(b.1, 56.0 + 80.0);
        assert_eq!(c.1, 2.0 * (56.0 + 80.0));
        assert!((b.0 - d.0).abs() >= 140.0 + 60.0, "{b:?} {d:?}");
        assert_eq!(c.0, b.0, "c stays under its parent");
        // The parent is centred over its children; the diagram starts at x = 0.
        assert_eq!(a.0 + 70.0, (b.0 + d.0) / 2.0 + 70.0);
        assert_eq!(at.iter().map(|p| p.0).fold(f64::INFINITY, f64::min), 0.0);
    }

    #[test]
    fn cycles_self_loops_and_left_to_right() {
        // a → b → c → a, b → b: three layers anyway.
        let at = layered(
            &[SIZE; 3],
            &[(0, 1), (1, 2), (2, 0), (1, 1)],
            true,
            100.0,
            40.0,
        );
        assert_eq!(at[0], (0.0, 0.0));
        assert_eq!(at[1], (140.0 + 100.0, 0.0));
        assert_eq!(at[2], (2.0 * (140.0 + 100.0), 0.0));
        // Two nodes pointing at each other, and unconnected ones: nothing overlaps.
        let at = layered(&[SIZE; 4], &[(0, 1), (1, 0)], false, 80.0, 60.0);
        for i in 0..4 {
            for j in i + 1..4 {
                assert!(!overlaps(at[i], at[j], SIZE), "{i} {j}: {at:?}");
            }
        }
    }

    #[test]
    fn barycenter_sweeps_uncross_edges() {
        // Layer 1 given as [x, y], but a → y and b → x with a left of b: they swap.
        let at = layered(&[SIZE; 4], &[(0, 3), (1, 2)], false, 80.0, 60.0);
        assert!(at[0].0 < at[1].0);
        assert!(at[3].0 < at[2].0, "{at:?}");
    }

    #[test]
    fn text_is_measured_in_wrapped_lines() {
        assert_eq!(lines("", Some(24)), (1, 0));
        assert_eq!(lines("Sync server", Some(24)), (1, 11));
        // Words wrap at 24 columns; a long word is cut.
        assert_eq!(
            lines("the quick brown fox jumps over the lazy dog", Some(24)),
            (2, 23)
        );
        assert_eq!(lines(&"x".repeat(50), Some(24)), (3, 24));
        assert_eq!(lines("one\ntwo three", None), (2, 9));
        // CJK characters are twice as wide.
        assert_eq!(lines("同步服务器", Some(24)), (1, 10));
        // A free text is as wide as its longest line, or wraps to the width it is given.
        assert_eq!(text_box("one two three four", 1.0, None), (152.0, 24.0));
        assert_eq!(
            text_box("one two three four", 1.0, Some(80.0)),
            (80.0, 72.0)
        );
        assert_eq!(node_size("rect", "DB"), (140.0, 56.0));
        let (w, h) = node_size("rect", "a label that is long enough to wrap");
        assert!(w > 140.0 && h > 56.0, "{w} {h}");
        let (dw, dh) = node_size("diamond", "Valid?");
        assert!(dw >= 160.0 && dh >= 90.0);
    }

    #[test]
    fn borders_and_bounds() {
        let b = Bounds {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 50.0,
        };
        assert_eq!(border_toward(&b, (150.0, 25.0)), (100.0, 25.0));
        assert_eq!(border_toward(&b, (50.0, -75.0)), (50.0, 0.0));
        assert_eq!(border_toward(&b, (50.0, 25.0)), (50.0, 25.0));
        let geometry = serde_json::json!({"points": [[5, 7, 0.5], [-3, 20]]});
        assert_eq!(
            points_box(&geometry),
            Some(Bounds {
                x: -3.0,
                y: 7.0,
                w: 8.0,
                h: 13.0
            })
        );
    }
}
