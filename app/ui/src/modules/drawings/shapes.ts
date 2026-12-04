// The outlines a shape element can have (DECISIONS D103): how each is drawn with rough.js in the shape's own box
// (0, 0, w, h), where its text goes, and where a point meets its outline (connectors, hit tests). Adding a shape is one
// entry here (plus its name in core's `SHAPES`).
import rough from 'roughjs';
import type { Drawable, Options } from 'roughjs/bin/core';
import type { RoughGenerator } from 'roughjs/bin/generator';
import { FILL_VAR, INK_VAR, STROKE_PX, type Point, type Rect, type ShapeName, type Style } from './model';

const generator = rough.generator();

export interface ShapeDef {
  /** The outline (and its fill) in the shape's box. */
  draw: (g: RoughGenerator, w: number, h: number, o: Options, s: Style) => Drawable[];
  /** Where the text goes, in the shape's box. */
  textBox: (w: number, h: number) => Rect;
  /** How a line from the centre meets the outline. */
  outline: 'rect' | 'ellipse' | 'diamond';
}

const inset = (w: number, h: number, d: number): Rect => ({ x: d, y: d, w: Math.max(0, w - 2 * d), h: Math.max(0, h - 2 * d) });

function roundedRect(w: number, h: number, r: number): string {
  const rr = Math.max(0, Math.min(r, w / 2, h / 2));
  return `M ${rr} 0 L ${w - rr} 0 Q ${w} 0 ${w} ${rr} L ${w} ${h - rr} Q ${w} ${h} ${w - rr} ${h} L ${rr} ${h} Q 0 ${h} 0 ${h - rr} L 0 ${rr} Q 0 0 ${rr} 0 Z`;
}

export const SHAPE_DEFS: Record<ShapeName, ShapeDef> = {
  rect: {
    draw: (g, w, h, o, s) =>
      s.edges === 'round' ? [g.path(roundedRect(w, h, Math.min(16, Math.min(w, h) * 0.12)), o)] : [g.rectangle(0, 0, w, h, o)],
    textBox: (w, h) => inset(w, h, 8),
    outline: 'rect',
  },
  diamond: {
    draw: (g, w, h, o) => [g.polygon([[w / 2, 0], [w, h / 2], [w / 2, h], [0, h / 2]], o)],
    textBox: (w, h) => ({ x: w / 4, y: h / 4, w: w / 2, h: h / 2 }),
    outline: 'diamond',
  },
  ellipse: {
    draw: (g, w, h, o) => [g.ellipse(w / 2, h / 2, w, h, o)],
    textBox: (w, h) => ({ x: w * 0.15, y: h * 0.15, w: w * 0.7, h: h * 0.7 }),
    outline: 'ellipse',
  },
  roundrect: {
    draw: (g, w, h, o) => [g.path(roundedRect(w, h, Math.min(w, h) * 0.3), o)],
    textBox: (w, h) => inset(w, h, 10),
    outline: 'rect',
  },
  parallelogram: {
    draw: (g, w, h, o) => {
      const k = Math.min(w * 0.2, h * 0.5);
      return [g.polygon([[k, 0], [w, 0], [w - k, h], [0, h]], o)];
    },
    textBox: (w, h) => {
      const k = Math.min(w * 0.2, h * 0.5);
      return { x: k, y: 6, w: Math.max(0, w - 2 * k), h: Math.max(0, h - 12) };
    },
    outline: 'rect',
  },
  terminator: {
    draw: (g, w, h, o) => {
      const r = Math.min(h / 2, w / 2);
      return [g.path(`M ${r} 0 L ${w - r} 0 A ${r} ${r} 0 0 1 ${w - r} ${h} L ${r} ${h} A ${r} ${r} 0 0 1 ${r} 0 Z`, o)];
    },
    textBox: (w, h) => ({ x: Math.min(h / 2, w / 2) * 0.6, y: 4, w: Math.max(0, w - Math.min(h, w) * 0.6), h: Math.max(0, h - 8) }),
    outline: 'rect',
  },
  cylinder: {
    draw: (g, w, h, o) => {
      const ry = Math.min(h * 0.15, 18);
      return [
        g.path(`M 0 ${ry} A ${w / 2} ${ry} 0 0 1 ${w} ${ry} L ${w} ${h - ry} A ${w / 2} ${ry} 0 0 1 0 ${h - ry} Z`, o),
        g.path(`M 0 ${ry} A ${w / 2} ${ry} 0 0 0 ${w} ${ry}`, { ...o, fill: undefined }),
      ];
    },
    textBox: (w, h) => {
      const ry = Math.min(h * 0.15, 18);
      return { x: 8, y: ry * 2 + 4, w: Math.max(0, w - 16), h: Math.max(0, h - ry * 3 - 8) };
    },
    outline: 'rect',
  },
  document: {
    draw: (g, w, h, o) => {
      const a = Math.min(h * 0.1, 14);
      return [g.path(`M 0 0 L ${w} 0 L ${w} ${h - a} Q ${w * 0.75} ${h - 3 * a} ${w / 2} ${h - a} T 0 ${h - a} Z`, o)];
    },
    textBox: (w, h) => ({ x: 8, y: 8, w: Math.max(0, w - 16), h: Math.max(0, h - 8 - Math.min(h * 0.1, 14) * 2) }),
    outline: 'rect',
  },
  note: {
    draw: (g, w, h, o) => {
      const f = Math.min(24, Math.min(w, h) * 0.2);
      return [
        g.polygon([[0, 0], [w - f, 0], [w, f], [w, h], [0, h]], o),
        g.linearPath([[w - f, 0], [w - f, f], [w, f]], { ...o, fill: undefined }),
      ];
    },
    textBox: (w, h) => inset(w, h, 10),
    outline: 'rect',
  },
  actor: {
    draw: (g, w, h, o) => {
      const head = Math.min(w, h) * 0.28;
      const neck = head;
      const hip = h * 0.66;
      const line = { ...o, fill: undefined };
      return [
        g.circle(w / 2, head / 2, head, o),
        g.line(w / 2, neck, w / 2, hip, line),
        g.line(w * 0.1, h * 0.38, w * 0.9, h * 0.38, line),
        g.line(w / 2, hip, w * 0.15, h, line),
        g.line(w / 2, hip, w * 0.85, h, line),
      ];
    },
    // The name goes under the figure.
    textBox: (w, h) => ({ x: -w, y: h + 4, w: w * 3, h: 28 }),
    outline: 'rect',
  },
  cloud: {
    draw: (g, w, h, o) => {
      const X = (f: number) => (f * w).toFixed(1);
      const Y = (f: number) => (f * h).toFixed(1);
      return [
        g.path(
          `M ${X(0.25)} ${Y(0.3)} C ${X(0.05)} ${Y(0.3)} ${X(0)} ${Y(0.6)} ${X(0.16)} ${Y(0.65)} ` +
            `C ${X(0)} ${Y(0.78)} ${X(0.2)} ${Y(1)} ${X(0.32)} ${Y(0.88)} C ${X(0.4)} ${Y(1.02)} ${X(0.64)} ${Y(1.02)} ${X(0.7)} ${Y(0.88)} ` +
            `C ${X(0.86)} ${Y(0.9)} ${X(0.98)} ${Y(0.78)} ${X(0.92)} ${Y(0.62)} C ${X(1.02)} ${Y(0.5)} ${X(0.95)} ${Y(0.25)} ${X(0.76)} ${Y(0.27)} ` +
            `C ${X(0.74)} ${Y(0.04)} ${X(0.46)} ${Y(-0.02)} ${X(0.4)} ${Y(0.14)} C ${X(0.32)} ${Y(0.06)} ${X(0.2)} ${Y(0.12)} ${X(0.25)} ${Y(0.3)} Z`,
          o,
        ),
      ];
    },
    textBox: (w, h) => ({ x: w * 0.18, y: h * 0.3, w: w * 0.64, h: h * 0.5 }),
    outline: 'ellipse',
  },
  hexagon: {
    draw: (g, w, h, o) => {
      const k = Math.min(w * 0.25, h * 0.5);
      return [g.polygon([[k, 0], [w - k, 0], [w, h / 2], [w - k, h], [k, h], [0, h / 2]], o)];
    },
    textBox: (w, h) => {
      const k = Math.min(w * 0.25, h * 0.5);
      return { x: k * 0.6, y: 6, w: Math.max(0, w - k * 1.2), h: Math.max(0, h - 12) };
    },
    outline: 'rect',
  },
  triangle: {
    draw: (g, w, h, o) => [g.polygon([[w / 2, 0], [w, h], [0, h]], o)],
    textBox: (w, h) => ({ x: w * 0.25, y: h * 0.45, w: w * 0.5, h: h * 0.5 }),
    outline: 'diamond',
  },
};

export const shapeDef = (name: string): ShapeDef => SHAPE_DEFS[name as ShapeName] ?? SHAPE_DEFS.rect;

/** The rough.js options of a style (roughness 0 = clean lines, like draw.io). */
export function roughOptions(s: Style, fill = true): Options {
  const clean = s.roughness === 0;
  const width = STROKE_PX[s.width];
  return {
    seed: s.seed || 1,
    roughness: [0, 1, 2.2][s.roughness],
    bowing: clean ? 0 : s.roughness,
    stroke: INK_VAR[s.stroke],
    strokeWidth: width,
    fill: fill && s.fill !== 'none' ? FILL_VAR[s.fill] : undefined,
    fillStyle: s.fillStyle === 'cross' ? 'cross-hatch' : s.fillStyle,
    hachureGap: width * 4 + 2,
    fillWeight: Math.max(1, width / 2),
    disableMultiStroke: clean,
    disableMultiStrokeFill: clean,
    preserveVertices: clean,
  };
}

export interface RoughPath {
  d: string;
  stroke: string;
  strokeWidth: number;
  fill: string;
  /** Part of the outline (a stroke of the stroke colour), so it takes the dash pattern. */
  outline: boolean;
}

const CACHE_LIMIT = 4000;
const cache = new Map<string, RoughPath[]>();

/** rough.js paths, generated once per key and kept (bounded): redrawing never "jumps" and moving costs nothing. */
export function cachedPaths(key: string, strokeColour: string, make: (g: RoughGenerator) => Drawable[]): RoughPath[] {
  const hit = cache.get(key);
  if (hit) return hit;
  const paths = make(generator)
    .flatMap((d) => generator.toPaths(d))
    .map((p) => ({ d: p.d, stroke: p.stroke, strokeWidth: p.strokeWidth, fill: p.fill ?? 'none', outline: p.stroke === strokeColour && (p.fill ?? 'none') === 'none' }));
  if (cache.size >= CACHE_LIMIT) {
    const oldest = cache.keys().next().value;
    if (oldest !== undefined) cache.delete(oldest);
  }
  cache.set(key, paths);
  return paths;
}

/** The paths of a shape of size w × h with a style. */
export function shapePaths(shape: string, w: number, h: number, s: Style): RoughPath[] {
  const W = Math.round(w * 10) / 10;
  const H = Math.round(h * 10) / 10;
  const key = `shape|${shape}|${W}|${H}|${s.stroke}|${s.fill}|${s.fillStyle}|${s.width}|${s.roughness}|${s.edges}|${s.seed}`;
  const o = roughOptions(s);
  return cachedPaths(key, String(o.stroke), (g) => shapeDef(shape).draw(g, Math.max(1, W), Math.max(1, H), o, s));
}

/** Where the line from the centre of `r` toward `toward` crosses the outline. */
export function outlinePoint(outline: ShapeDef['outline'], r: Rect, toward: Point): Point {
  const cx = r.x + r.w / 2;
  const cy = r.y + r.h / 2;
  const dx = toward.x - cx;
  const dy = toward.y - cy;
  if (dx === 0 && dy === 0) return { x: cx, y: r.y };
  const a = Math.max(r.w / 2, 0.5);
  const b = Math.max(r.h / 2, 0.5);
  let t: number;
  if (outline === 'ellipse') t = 1 / Math.sqrt((dx * dx) / (a * a) + (dy * dy) / (b * b));
  else if (outline === 'diamond') t = 1 / (Math.abs(dx) / a + Math.abs(dy) / b);
  else t = Math.min(dx === 0 ? Infinity : a / Math.abs(dx), dy === 0 ? Infinity : b / Math.abs(dy));
  return { x: cx + dx * t, y: cy + dy * t };
}

/** Whether `p` is inside the outline of a shape at `r`. */
export function insideOutline(outline: ShapeDef['outline'], r: Rect, p: Point): boolean {
  const a = r.w / 2;
  const b = r.h / 2;
  const dx = p.x - (r.x + a);
  const dy = p.y - (r.y + b);
  if (a <= 0 || b <= 0) return false;
  if (outline === 'ellipse') return (dx * dx) / (a * a) + (dy * dy) / (b * b) <= 1;
  if (outline === 'diamond') return Math.abs(dx) / a + Math.abs(dy) / b <= 1;
  return Math.abs(dx) <= a && Math.abs(dy) <= b;
}

/** The middle of one side of a box (connection points, n / e / s / w). */
export function sidePoint(r: Rect, side: 'n' | 'e' | 's' | 'w'): Point {
  switch (side) {
    case 'n':
      return { x: r.x + r.w / 2, y: r.y };
    case 's':
      return { x: r.x + r.w / 2, y: r.y + r.h };
    case 'e':
      return { x: r.x + r.w, y: r.y + r.h / 2 };
    default:
      return { x: r.x, y: r.y + r.h / 2 };
  }
}
