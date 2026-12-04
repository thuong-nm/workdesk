// How each element is drawn, as SVG (D103): shapes and connectors with rough.js (paths cached per shape, size and
// style), freehand strokes with perfect-freehand, text laid out by textLayout.ts. Colours are CSS variables of
// palette roles (D108), so a drawing follows the theme; the exporter swaps in the paper values.
import { memo } from 'react';
import { getStroke } from 'perfect-freehand';
import {
  boxOf,
  FILL_VAR,
  FONT_FAMILY,
  HIGHLIGHTER_PX,
  INK_VAR,
  PEN_PX,
  pointsOf,
  STROKE_PX,
  styleOf,
  type DrawingElement,
  type Point,
  type Style,
} from './model';
import { cachedPaths, roughOptions, shapeDef, shapePaths, type RoughPath } from './shapes';
import { layoutText, type TextLayout } from './textLayout';
import { midpoint } from './routing';

/** The dash pattern of an outline. */
export function dashArray(s: Style): string | undefined {
  const w = STROKE_PX[s.width];
  if (s.dash === 'dashed') return `${w * 4 + 4} ${w * 3 + 4}`;
  if (s.dash === 'dotted') return `0.5 ${w * 2.5 + 2}`;
  return undefined;
}

function Paths({ paths, s }: { paths: RoughPath[]; s: Style }) {
  const dash = dashArray(s);
  return (
    <>
      {paths.map((p, i) => (
        <path
          key={i}
          d={p.d}
          style={{ stroke: p.stroke === 'none' ? 'none' : p.stroke, strokeWidth: p.strokeWidth, fill: p.fill }}
          strokeDasharray={p.outline ? dash : undefined}
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      ))}
    </>
  );
}

/** SVG path data of a perfect-freehand outline (quadratic curves through the midpoints). */
export function outlinePath(outline: number[][]): string {
  if (outline.length < 2) return '';
  const [first, ...rest] = outline;
  let d = `M ${first[0].toFixed(1)} ${first[1].toFixed(1)} Q`;
  for (let i = 0; i < outline.length; i++) {
    const [x0, y0] = outline[i];
    const [x1, y1] = rest[i] ?? first;
    d += ` ${x0.toFixed(1)} ${y0.toFixed(1)} ${((x0 + x1) / 2).toFixed(1)} ${((y0 + y1) / 2).toFixed(1)}`;
  }
  return `${d} Z`;
}

/** The filled outline of a freehand stroke. */
export function strokeOutline(el: DrawingElement): string {
  const s = styleOf(el);
  const points = pointsOf(el);
  const highlighter = el.shape === 'highlighter';
  const simulated = el.geometry.simulated === true;
  const outline = getStroke(points, {
    size: highlighter ? HIGHLIGHTER_PX[s.width] : PEN_PX[s.width],
    thinning: highlighter ? 0 : 0.55,
    smoothing: 0.5,
    streamline: 0.45,
    simulatePressure: simulated,
    start: { cap: true },
    end: { cap: true },
    last: true,
  });
  return outlinePath(outline);
}

/** Baseline of line `i` of a text whose block starts at `top`. */
const baseline = (top: number, i: number, t: TextLayout) => top + i * t.lineHeight + (t.lineHeight - t.fontPx) / 2 + t.fontPx * 0.8;

/** Lines of text in a box, aligned and vertically centred (`valign` 'top' for free text). */
export function TextLines({ text, s, box, valign = 'middle', layout }: {
  text: string;
  s: Style;
  box: { x: number; y: number; w: number; h: number };
  valign?: 'top' | 'middle';
  layout?: TextLayout;
}) {
  const t = layout ?? layoutText(text, s.font, s.fontSize, box.w > 0 ? box.w : Infinity);
  const top = valign === 'middle' ? box.y + (box.h - t.height) / 2 : box.y;
  const anchor = s.align === 'left' ? 'start' : s.align === 'right' ? 'end' : 'middle';
  const x = s.align === 'left' ? box.x : s.align === 'right' ? box.x + box.w : box.x + box.w / 2;
  return (
    <text
      x={x}
      textAnchor={anchor}
      style={{ fill: INK_VAR[s.stroke], fontFamily: FONT_FAMILY[s.font], fontSize: t.fontPx, whiteSpace: 'pre' }}
    >
      {t.lines.map((line, i) => (
        <tspan key={i} x={x} y={baseline(top, i, t)}>
          {line}
        </tspan>
      ))}
    </text>
  );
}

function ShapeView({ el, hideText }: { el: DrawingElement; hideText: boolean }) {
  const s = styleOf(el);
  const r = boxOf(el);
  const angle = typeof el.geometry.angle === 'number' ? el.geometry.angle : 0;
  const paths = shapePaths(el.shape, r.w, r.h, s);
  const tb = shapeDef(el.shape).textBox(r.w, r.h);
  return (
    <g transform={`translate(${r.x} ${r.y})${angle ? ` rotate(${angle} ${r.w / 2} ${r.h / 2})` : ''}`} opacity={s.opacity / 100}>
      <Paths paths={paths} s={s} />
      {!hideText && el.text && <TextLines text={el.text} s={s} box={tb} />}
    </g>
  );
}

function StrokeView({ el }: { el: DrawingElement }) {
  const s = styleOf(el);
  const colour = el.shape === 'highlighter' ? FILL_VAR[s.fill === 'none' ? 'yellow' : s.fill] : INK_VAR[s.stroke];
  return <path d={strokeOutline(el)} style={{ fill: colour }} opacity={s.opacity / 100} />;
}

function FreeTextView({ el }: { el: DrawingElement }) {
  const s = styleOf(el);
  const r = boxOf(el);
  return (
    <g opacity={s.opacity / 100}>
      <TextLines text={el.text} s={s} box={{ x: r.x, y: r.y, w: r.w, h: r.h }} valign="top" layout={layoutText(el.text, s.font, s.fontSize)} />
    </g>
  );
}

/** Arrowhead strokes at `tip`, pointing away from `from`. */
function headShapes(kind: Style['end'], tip: Point, from: Point, size: number): { lines: Point[][]; dot: number | null; closed: boolean } {
  const ang = Math.atan2(tip.y - from.y, tip.x - from.x);
  const at = (a: number, len: number) => ({ x: tip.x - Math.cos(a) * len, y: tip.y - Math.sin(a) * len });
  switch (kind) {
    case 'arrow':
      return { lines: [[at(ang - 0.5, size), tip, at(ang + 0.5, size)]], dot: null, closed: false };
    case 'triangle':
      return { lines: [[at(ang - 0.45, size), tip, at(ang + 0.45, size)]], dot: null, closed: true };
    case 'bar': {
      const p = Math.PI / 2;
      return { lines: [[{ x: tip.x + Math.cos(ang + p) * size * 0.5, y: tip.y + Math.sin(ang + p) * size * 0.5 }, { x: tip.x - Math.cos(ang + p) * size * 0.5, y: tip.y - Math.sin(ang + p) * size * 0.5 }]], dot: null, closed: false };
    }
    case 'dot':
      return { lines: [], dot: size * 0.55, closed: false };
    default:
      return { lines: [], dot: null, closed: false };
  }
}

/** The rough paths of a connector along `pts`, arrowheads included. */
export function connectorPaths(pts: Point[], s: Style): RoughPath[] {
  const key = `conn|${pts.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(';')}|${s.stroke}|${s.width}|${s.roughness}|${s.seed}|${s.start}|${s.end}`;
  const o = { ...roughOptions(s, false) };
  return cachedPaths(key, String(o.stroke), (g) => {
    const out = [g.linearPath(pts.map((p) => [p.x, p.y] as [number, number]), o)];
    const size = Math.max(10, STROKE_PX[s.width] * 3 + 7);
    const ends: [Style['end'], Point, Point][] = [];
    if (pts.length >= 2) {
      ends.push([s.end, pts[pts.length - 1], pts[pts.length - 2]]);
      ends.push([s.start, pts[0], pts[1]]);
    }
    for (const [kind, tip, from] of ends) {
      const h = headShapes(kind, tip, from, size);
      for (const line of h.lines) {
        const arr = line.map((p) => [p.x, p.y] as [number, number]);
        out.push(h.closed ? g.polygon(arr, { ...o, fill: String(o.stroke), fillStyle: 'solid' }) : g.linearPath(arr, o));
      }
      if (h.dot !== null) out.push(g.circle(tip.x, tip.y, h.dot * 2, { ...o, fill: String(o.stroke), fillStyle: 'solid' }));
    }
    return out;
  });
}

function ConnectorView({ el, path, hideText }: { el: DrawingElement; path: Point[]; hideText: boolean }) {
  const s = styleOf(el);
  const paths = connectorPaths(path, s);
  let label = null;
  if (el.text && !hideText) {
    const t = layoutText(el.text, s.font, s.fontSize, 220);
    const m = midpoint(path);
    const pad = 4;
    label = (
      <>
        <rect
          x={m.x - t.width / 2 - pad}
          y={m.y - t.height / 2 - pad}
          width={t.width + 2 * pad}
          height={t.height + 2 * pad}
          style={{ fill: 'var(--wd-color-canvas)' }}
        />
        <TextLines text={el.text} s={{ ...s, align: 'center' }} box={{ x: m.x - t.width / 2, y: m.y - t.height / 2, w: t.width, h: t.height }} layout={t} />
      </>
    );
  }
  return (
    <g opacity={s.opacity / 100}>
      <Paths paths={paths} s={s} />
      {label}
    </g>
  );
}

const samePath = (a?: Point[] | null, b?: Point[] | null) =>
  a === b || (!!a && !!b && a.length === b.length && a.every((p, i) => p.x === b[i].x && p.y === b[i].y));

/**
 * One element. A connector needs its `path` (routing.ts); without one it is not drawn. `hideText` while its text is
 * being edited in place.
 */
export const ElementView = memo(
  function ElementView({ el, path, hideText = false }: { el: DrawingElement; path?: Point[] | null; hideText?: boolean }) {
    switch (el.kind) {
      case 'shape':
        return <ShapeView el={el} hideText={hideText} />;
      case 'stroke':
        return <StrokeView el={el} />;
      case 'text':
        return hideText ? null : <FreeTextView el={el} />;
      case 'connector':
        return path ? <ConnectorView el={el} path={path} hideText={hideText} /> : null;
      default:
        return null;
    }
  },
  (a, b) => a.el === b.el && a.hideText === b.hideText && samePath(a.path, b.path),
);
