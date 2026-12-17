// Which element is under the pointer. Pure and unit-tested: the canvas calls it with the stacked elements and the
// connectors' computed paths. An unfilled shape is picked by its outline (or its text), like Excalidraw, so a click
// inside an empty frame can still start a selection box over what it frames.
import { distToPolyline, inflate, contains } from './geometry';
import { boxOf, pointsOf, styleOf, STROKE_PX, type DrawingElement, type Point, type Rect } from './model';
import { insideOutline, shapeDef } from './shapes';
import { strokeRadius } from './geometry';
import { layoutText } from './textLayout';
import { midpoint } from './routing';

const deflate = (r: Rect, d: number): Rect => ({ x: r.x + d, y: r.y + d, w: Math.max(0, r.w - 2 * d), h: Math.max(0, r.h - 2 * d) });

/** Whether `p` touches `el` within `tol` (drawing px). */
export function hits(el: DrawingElement, p: Point, tol: number, path?: Point[] | null): boolean {
  switch (el.kind) {
    case 'stroke': {
      const pts = pointsOf(el).map(([x, y]) => ({ x, y }));
      return distToPolyline(p, pts) <= strokeRadius(el) + tol;
    }
    case 'text':
      return contains(inflate(boxOf(el), tol), p);
    case 'shape': {
      const r = boxOf(el);
      const def = shapeDef(el.shape);
      const s = styleOf(el);
      if (s.fill !== 'none' || el.text) {
        if (insideOutline(def.outline, inflate(r, tol), p)) return true;
      }
      if (el.text) {
        const tb = def.textBox(r.w, r.h);
        if (contains({ x: r.x + tb.x, y: r.y + tb.y, w: tb.w, h: tb.h }, p)) return true;
      }
      const edge = tol + STROKE_PX[s.width] / 2;
      return insideOutline(def.outline, inflate(r, edge), p) && !insideOutline(def.outline, deflate(r, edge), p);
    }
    case 'connector': {
      if (!path) return false;
      if (distToPolyline(p, path) <= tol + STROKE_PX[styleOf(el).width] / 2) return true;
      if (el.text) {
        const s = styleOf(el);
        const t = layoutText(el.text, s.font, s.fontSize, 220);
        const m = midpoint(path);
        return contains({ x: m.x - t.width / 2 - 4, y: m.y - t.height / 2 - 4, w: t.width + 8, h: t.height + 8 }, p);
      }
      return false;
    }
    default:
      return false;
  }
}

/** The topmost element under `p` (`stacked` is bottom first), optionally only among some kinds. */
export function topHit(
  stacked: DrawingElement[],
  p: Point,
  tol: number,
  paths: Map<string, Point[] | null>,
  accept: (el: DrawingElement) => boolean = () => true,
): DrawingElement | null {
  for (let i = stacked.length - 1; i >= 0; i--) {
    const el = stacked[i];
    if (accept(el) && hits(el, p, tol, paths.get(el.id))) return el;
  }
  return null;
}

/**
 * What typing at `p` edits, a double-click or the Text tool: the text or shape under the pointer (and the connector,
 * with `connectors`), else the topmost shape whose outline encloses `p`, filled or not, as Excalidraw does, so a label
 * goes in the middle of an empty frame instead of a loose text on top of it. Null: a new free text.
 */
export function textTarget(
  stacked: DrawingElement[],
  p: Point,
  tol: number,
  paths: Map<string, Point[] | null>,
  connectors: boolean,
): DrawingElement | null {
  const hit = topHit(stacked, p, tol, paths, (el) => el.kind === 'text' || el.kind === 'shape' || (connectors && el.kind === 'connector'));
  if (hit) return hit;
  for (let i = stacked.length - 1; i >= 0; i--) {
    const el = stacked[i];
    if (el.kind === 'shape' && insideOutline(shapeDef(el.shape).outline, boxOf(el), p)) return el;
  }
  return null;
}

/** Whether a connector end at `p` is on `el`, a shape or a text (its inside counts, filled or not). */
function holdsEnd(el: DrawingElement, p: Point): boolean {
  const area = inflate(boxOf(el), 8);
  if (el.kind === 'shape') return insideOutline(shapeDef(el.shape).outline, area, p);
  return el.kind === 'text' && contains(area, p);
}

/**
 * The shape or text under `p` that a connector end could be bound to. One that holds the `other` end too is passed
 * over: a line drawn inside a shape stays where it is drawn instead of jumping to the outline, and what is inside a
 * frame connects to its neighbours, not to the frame.
 */
export function bindTarget(stacked: DrawingElement[], p: Point, other: Point | null): DrawingElement | null {
  for (let i = stacked.length - 1; i >= 0; i--) {
    const el = stacked[i];
    if (holdsEnd(el, p) && !(other && holdsEnd(el, other))) return el;
  }
  return null;
}
