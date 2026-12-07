// Plain geometry for the editor: bounding boxes, hit tests, simplifying freehand points, snapping. Pure and
// unit-tested; everything is in drawing coordinates (px at 100 %, y down).
import { boxOf, pointsOf, styleOf, HIGHLIGHTER_PX, PEN_PX, type DrawingElement, type Point, type Rect } from './model';

export const rectUnion = (rects: Rect[]): Rect | null => {
  if (rects.length === 0) return null;
  let x1 = Infinity;
  let y1 = Infinity;
  let x2 = -Infinity;
  let y2 = -Infinity;
  for (const r of rects) {
    x1 = Math.min(x1, r.x);
    y1 = Math.min(y1, r.y);
    x2 = Math.max(x2, r.x + r.w);
    y2 = Math.max(y2, r.y + r.h);
  }
  return { x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
};

export const pointsBox = (pts: readonly (readonly number[])[]): Rect | null => {
  if (pts.length === 0) return null;
  let x1 = Infinity;
  let y1 = Infinity;
  let x2 = -Infinity;
  let y2 = -Infinity;
  for (const p of pts) {
    x1 = Math.min(x1, p[0]);
    y1 = Math.min(y1, p[1]);
    x2 = Math.max(x2, p[0]);
    y2 = Math.max(y2, p[1]);
  }
  return { x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
};

export const inflate = (r: Rect, d: number): Rect => ({ x: r.x - d, y: r.y - d, w: r.w + 2 * d, h: r.h + 2 * d });

export const contains = (r: Rect, p: Point) => p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h;

export const intersects = (a: Rect, b: Rect) => a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h;

/** Whether `inner` lies entirely inside `outer`. */
export const inside = (inner: Rect, outer: Rect) =>
  inner.x >= outer.x && inner.y >= outer.y && inner.x + inner.w <= outer.x + outer.w && inner.y + inner.h <= outer.y + outer.h;

/** The rectangle spanned by two corners, in any order. */
export const spanRect = (a: Point, b: Point): Rect => ({
  x: Math.min(a.x, b.x),
  y: Math.min(a.y, b.y),
  w: Math.abs(b.x - a.x),
  h: Math.abs(b.y - a.y),
});

export const center = (r: Rect): Point => ({ x: r.x + r.w / 2, y: r.y + r.h / 2 });

/** Distance from `p` to the segment a–b. */
export function distToSegment(p: Point, a: Point, b: Point): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const len2 = dx * dx + dy * dy;
  const t = len2 === 0 ? 0 : Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2));
  return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
}

/** Distance from `p` to a polyline. */
export function distToPolyline(p: Point, pts: readonly Point[]): number {
  if (pts.length === 0) return Infinity;
  if (pts.length === 1) return Math.hypot(p.x - pts[0].x, p.y - pts[0].y);
  let d = Infinity;
  for (let i = 1; i < pts.length; i++) d = Math.min(d, distToSegment(p, pts[i - 1], pts[i]));
  return d;
}

/** Ramer–Douglas–Peucker: drops points closer than `epsilon` to the line through their neighbours. */
export function simplify<T extends readonly number[]>(pts: readonly T[], epsilon: number): T[] {
  if (pts.length <= 2) return [...pts];
  const keep = new Uint8Array(pts.length);
  keep[0] = 1;
  keep[pts.length - 1] = 1;
  const stack: [number, number][] = [[0, pts.length - 1]];
  while (stack.length) {
    const [s, e] = stack.pop()!;
    let worst = -1;
    let at = -1;
    const a = { x: pts[s][0], y: pts[s][1] };
    const b = { x: pts[e][0], y: pts[e][1] };
    for (let i = s + 1; i < e; i++) {
      const d = distToSegment({ x: pts[i][0], y: pts[i][1] }, a, b);
      if (d > worst) {
        worst = d;
        at = i;
      }
    }
    if (worst > epsilon && at > 0) {
      keep[at] = 1;
      stack.push([s, at], [at, e]);
    }
  }
  return pts.filter((_, i) => keep[i] === 1);
}

/** Rounds to one decimal (what is stored: D104 keeps records small). */
export const round1 = (n: number) => Math.round(n * 10) / 10;

/** The most a freehand stroke stores, well inside core's limits (20 000 points, 128 KiB of geometry: D107). */
export const STROKE_MAX_POINTS = 5000;
export const STROKE_MAX_BYTES = 100 * 1024;

/**
 * The points a freehand stroke stores: the ones it was drawn with. perfect-freehand's streamline and simulated
 * pressure depend on how close together the points are, so a thinned-out stroke would be drawn differently from the
 * one seen while drawing (its corners cut, its line thinner). Only a stroke too big to store is simplified, just
 * enough to fit.
 */
export function strokeToStore(points: readonly (readonly number[])[]): number[][] {
  let out = points.map((p) => [...p]);
  for (let eps = 0.25; out.length > STROKE_MAX_POINTS || JSON.stringify(out).length > STROKE_MAX_BYTES; eps *= 2) {
    out = simplify(points, eps).map((p) => [...p]);
  }
  return out;
}

export const snap = (n: number, grid: number) => Math.round(n / grid) * grid;

/** The half-thickness of a stroke, for hit tests and bounds. */
export function strokeRadius(el: DrawingElement): number {
  const s = styleOf(el);
  return (el.shape === 'highlighter' ? HIGHLIGHTER_PX[s.width] : PEN_PX[s.width]) / 2;
}

/**
 * The box an element covers, as drawn. Connectors are not handled here (their path depends on the shapes they are
 * bound to: see routing.ts).
 */
export function elementBox(el: DrawingElement): Rect {
  if (el.kind === 'stroke') return inflate(pointsBox(pointsOf(el)) ?? { x: 0, y: 0, w: 0, h: 0 }, strokeRadius(el));
  if (el.kind === 'connector') return pointsBox(pointsOf(el)) ?? { x: 0, y: 0, w: 0, h: 0 };
  return boxOf(el);
}
