// Where a connector runs (DECISIONS D105): a connector stores what its ends are bound to, never its path, so the path
// is computed here from the shapes as they are now — moving a shape moves its arrows without writing them. Straight
// connectors aim at the other end; elbow connectors leave and enter a side at right angles. Pure and unit-tested.
import { boxOf, bindingOf, boundTo, type DrawingElement, type End, type Point, type Rect, type Route } from './model';
import { center } from './geometry';
import { outlinePoint, shapeDef, sidePoint } from './shapes';

/** Gap between an arrow's end and the outline it is bound to. */
export const GAP = 6;
/** How far an elbow connector runs straight out of a side before it turns. */
export const STUB = 20;

type Dir = 'n' | 'e' | 's' | 'w';
const VEC: Record<Dir, Point> = { n: { x: 0, y: -1 }, e: { x: 1, y: 0 }, s: { x: 0, y: 1 }, w: { x: -1, y: 0 } };

/** The elements a connector end may be bound to (shapes and text), by id. */
export type Lookup = (id: string) => DrawingElement | undefined;

const bindable = (el: DrawingElement | undefined): el is DrawingElement => !!el && !el.deleted && (el.kind === 'shape' || el.kind === 'text');

/** The side of `r` that faces `toward`: the axis with more room between the box's edge and the point. */
export function facingSide(r: Rect, toward: Point): Dir {
  const c = center(r);
  const dx = toward.x - c.x;
  const dy = toward.y - c.y;
  const roomX = Math.max(0, Math.abs(dx) - r.w / 2);
  const roomY = Math.max(0, Math.abs(dy) - r.h / 2);
  if (roomX > roomY || (roomX === roomY && Math.abs(dx) >= Math.abs(dy))) return dx >= 0 ? 'e' : 'w';
  return dy >= 0 ? 's' : 'n';
}

/** A rough position of an end, to aim the other end at. */
export function aim(end: End, lookup: Lookup): Point | null {
  const id = boundTo(end);
  if (id === null) return 'point' in end ? { x: end.point[0], y: end.point[1] } : null;
  const el = lookup(id);
  return bindable(el) ? center(boxOf(el)) : null;
}

interface Resolved {
  p: Point;
  /** The direction the line leaves the outline in (bound ends of elbow connectors). */
  dir: Dir | null;
}

function resolve(end: End, other: Point, route: Route, lookup: Lookup): Resolved | null {
  const id = boundTo(end);
  if (id === null) return 'point' in end ? { p: { x: end.point[0], y: end.point[1] }, dir: null } : null;
  const el = lookup(id);
  if (!bindable(el)) return null;
  const r = boxOf(el);
  const side = 'side' in end ? end.side : 'auto';
  if (side !== 'auto' || route === 'elbow') {
    const s: Dir = side === 'auto' ? facingSide(r, other) : side;
    const at = sidePoint(r, s);
    return { p: { x: at.x + VEC[s].x * GAP, y: at.y + VEC[s].y * GAP }, dir: s };
  }
  const outline = el.kind === 'text' ? 'rect' : shapeDef(el.shape).outline;
  const at = outlinePoint(outline, r, other);
  const c = center(r);
  const len = Math.hypot(at.x - c.x, at.y - c.y) || 1;
  return { p: { x: at.x + ((at.x - c.x) / len) * GAP, y: at.y + ((at.y - c.y) / len) * GAP }, dir: null };
}

const horizontal = (d: Dir) => d === 'e' || d === 'w';

/** Right-angled path from a to b leaving a in `da` and entering b against `db` (either may be free). */
export function elbow(a: Point, da: Dir | null, b: Point, db: Dir | null): Point[] {
  const sa = da ? { x: a.x + VEC[da].x * STUB, y: a.y + VEC[da].y * STUB } : a;
  const sb = db ? { x: b.x + VEC[db].x * STUB, y: b.y + VEC[db].y * STUB } : b;
  // A free end continues the way the other end is: mostly sideways or mostly up/down.
  const wide = Math.abs(sb.x - sa.x) >= Math.abs(sb.y - sa.y);
  const hA = da ? horizontal(da) : wide;
  const hB = db ? horizontal(db) : hA;
  let mid: Point[];
  if (hA && hB) {
    const mx = (sa.x + sb.x) / 2;
    mid = [{ x: mx, y: sa.y }, { x: mx, y: sb.y }];
  } else if (!hA && !hB) {
    const my = (sa.y + sb.y) / 2;
    mid = [{ x: sa.x, y: my }, { x: sb.x, y: my }];
  } else if (hA) {
    mid = [{ x: sb.x, y: sa.y }];
  } else {
    mid = [{ x: sa.x, y: sb.y }];
  }
  return tidy([a, sa, ...mid, sb, b]);
}

/** Drops repeated points and points in the middle of a straight run. */
export function tidy(pts: Point[]): Point[] {
  const out: Point[] = [];
  for (const p of pts) {
    const last = out[out.length - 1];
    if (last && Math.abs(last.x - p.x) < 0.01 && Math.abs(last.y - p.y) < 0.01) continue;
    out.push(p);
    while (out.length >= 3) {
      const [p0, p1, p2] = out.slice(-3);
      const cross = (p1.x - p0.x) * (p2.y - p1.y) - (p1.y - p0.y) * (p2.x - p1.x);
      const dot = (p1.x - p0.x) * (p2.x - p1.x) + (p1.y - p0.y) * (p2.y - p1.y);
      if (Math.abs(cross) < 0.01 && dot >= 0) out.splice(out.length - 2, 1);
      else break;
    }
  }
  return out;
}

/**
 * The path of a connector, or null when an end is bound to an element that is gone (erased or purged on another
 * device): then the connector is not drawn (D105).
 */
export function connectorPath(el: DrawingElement, lookup: Lookup): Point[] | null {
  const b = bindingOf(el);
  const aimFrom = aim(b.from, lookup);
  const aimTo = aim(b.to, lookup);
  if (!aimFrom || !aimTo) return null;
  const from = resolve(b.from, aimTo, b.route, lookup);
  const to = resolve(b.to, aimFrom, b.route, lookup);
  if (!from || !to) return null;
  if (b.route === 'elbow') return elbow(from.p, from.dir, to.p, to.dir);
  return [from.p, to.p];
}

/** The point halfway along a polyline (where a connector's label goes). */
export function midpoint(pts: Point[]): Point {
  if (pts.length === 0) return { x: 0, y: 0 };
  let total = 0;
  for (let i = 1; i < pts.length; i++) total += Math.hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y);
  let left = total / 2;
  for (let i = 1; i < pts.length; i++) {
    const seg = Math.hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y);
    if (seg >= left && seg > 0) {
      const t = left / seg;
      return { x: pts[i - 1].x + (pts[i].x - pts[i - 1].x) * t, y: pts[i - 1].y + (pts[i].y - pts[i - 1].y) * t };
    }
    left -= seg;
  }
  return pts[pts.length - 1];
}
