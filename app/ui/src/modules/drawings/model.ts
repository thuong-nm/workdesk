// The drawing model as the editor sees it (DECISIONS D103–D110, docs/ipc.md → Drawings). Elements come from
// `api.drawings*` as `DrawingElement`s whose `geometry`, `style` and `binding` are plain JSON; the helpers here read
// them with defaults, so an element written by Claude (MCP) or a newer app with keys missing still draws.
import type { DrawingElement, ElementInput, ElementKind } from '@/lib/api';

export type { DrawingElement, ElementKind };

/** Colours of a stroke, an outline or a text (palette roles, D108). */
export const INKS = ['ink', 'pencil', 'blue', 'green', 'red', 'orange'] as const;
export type Ink = (typeof INKS)[number];
/** Colours of a fill or a highlighter. */
export const FILLS = ['yellow', 'blue', 'green', 'pink', 'orange', 'red', 'pencil'] as const;
export type FillRole = (typeof FILLS)[number];

/** The outlines a shape may have: Excalidraw's three first, then draw.io-style ones (the shape library). */
export const BASIC_SHAPES = ['rect', 'diamond', 'ellipse'] as const;
export const LIBRARY_SHAPES = [
  'roundrect',
  'parallelogram',
  'terminator',
  'cylinder',
  'document',
  'note',
  'actor',
  'cloud',
  'hexagon',
  'triangle',
] as const;
export type ShapeName = (typeof BASIC_SHAPES)[number] | (typeof LIBRARY_SHAPES)[number];
export const SHAPES: readonly ShapeName[] = [...BASIC_SHAPES, ...LIBRARY_SHAPES];

export type Width = 's' | 'm' | 'l';
export type Dash = 'solid' | 'dashed' | 'dotted';
export type FillStyle = 'hachure' | 'cross' | 'solid';
export type Roughness = 0 | 1 | 2;
export type Edges = 'sharp' | 'round';
export type Font = 'hand' | 'body' | 'code';
export type FontSize = 's' | 'm' | 'l' | 'xl';
export type Align = 'left' | 'center' | 'right';
export type Arrowhead = 'none' | 'arrow' | 'triangle' | 'dot' | 'bar';
export type Route = 'straight' | 'elbow';
export type Side = 'n' | 'e' | 's' | 'w' | 'auto';

/** Every style key the editor knows, resolved (no missing values). */
export interface Style {
  stroke: Ink;
  fill: FillRole | 'none';
  fillStyle: FillStyle;
  width: Width;
  dash: Dash;
  roughness: Roughness;
  edges: Edges;
  font: Font;
  fontSize: FontSize;
  align: Align;
  /** 10–100. */
  opacity: number;
  /** rough.js seed: the same element always wobbles the same way. */
  seed: number;
  start: Arrowhead;
  end: Arrowhead;
}

export const DEFAULT_STYLE: Style = {
  stroke: 'ink',
  fill: 'none',
  fillStyle: 'hachure',
  width: 'm',
  dash: 'solid',
  roughness: 1,
  edges: 'round',
  font: 'hand',
  fontSize: 'm',
  align: 'center',
  opacity: 100,
  seed: 1,
  start: 'none',
  end: 'arrow',
};

const pick = <T extends string | number>(v: unknown, allowed: readonly T[], fallback: T): T =>
  allowed.includes(v as T) ? (v as T) : fallback;

/** An element's style with every key present (unknown or missing values take the default). */
export function styleOf(el: Pick<DrawingElement, 'style'>): Style {
  const s = el.style;
  const opacity = typeof s.opacity === 'number' && Number.isFinite(s.opacity) ? Math.min(100, Math.max(10, s.opacity)) : 100;
  const seed = typeof s.seed === 'number' && Number.isFinite(s.seed) ? Math.abs(Math.trunc(s.seed)) : 1;
  return {
    stroke: pick(s.stroke, INKS, DEFAULT_STYLE.stroke),
    fill: pick(s.fill, [...FILLS, 'none'] as const, DEFAULT_STYLE.fill),
    fillStyle: pick(s.fillStyle, ['hachure', 'cross', 'solid'] as const, DEFAULT_STYLE.fillStyle),
    width: pick(s.width, ['s', 'm', 'l'] as const, DEFAULT_STYLE.width),
    dash: pick(s.dash, ['solid', 'dashed', 'dotted'] as const, DEFAULT_STYLE.dash),
    roughness: pick(s.roughness, [0, 1, 2] as const, DEFAULT_STYLE.roughness),
    edges: pick(s.edges, ['sharp', 'round'] as const, DEFAULT_STYLE.edges),
    font: pick(s.font, ['hand', 'body', 'code'] as const, DEFAULT_STYLE.font),
    fontSize: pick(s.fontSize, ['s', 'm', 'l', 'xl'] as const, DEFAULT_STYLE.fontSize),
    align: pick(s.align, ['left', 'center', 'right'] as const, DEFAULT_STYLE.align),
    opacity,
    seed,
    start: pick(s.start, ['none', 'arrow', 'triangle', 'dot', 'bar'] as const, 'none'),
    end: pick(s.end, ['none', 'arrow', 'triangle', 'dot', 'bar'] as const, DEFAULT_STYLE.end),
  };
}

/** CSS colour of an ink role (DESIGN.md → Palette roles in drawings). */
export const INK_VAR: Record<Ink, string> = {
  ink: 'var(--wd-color-ink)',
  pencil: 'var(--wd-color-ink-muted)',
  blue: 'var(--wd-color-pen-blue)',
  green: 'var(--wd-color-pen-green)',
  red: 'var(--wd-color-pen-red)',
  orange: 'var(--wd-color-pen-orange)',
};

/** CSS colour of a fill / highlighter role. */
export const FILL_VAR: Record<FillRole, string> = {
  yellow: 'var(--wd-color-highlight-yellow)',
  blue: 'var(--wd-color-highlight-blue)',
  green: 'var(--wd-color-highlight-green)',
  pink: 'var(--wd-color-highlight-pink)',
  orange: 'var(--wd-color-highlight-orange)',
  red: 'var(--wd-color-highlight-red)',
  pencil: 'var(--wd-color-highlight-pencil)',
};

/** Stroke widths in px: outlines and arrows. */
export const STROKE_PX: Record<Width, number> = { s: 1.5, m: 2.5, l: 4 };
/** Freehand pen diameters in px. */
export const PEN_PX: Record<Width, number> = { s: 3, m: 5, l: 9 };
/** Highlighter diameters in px. */
export const HIGHLIGHTER_PX: Record<Width, number> = { s: 14, m: 22, l: 34 };
/** Font sizes in px (Excalidraw's steps). */
export const FONT_PX: Record<FontSize, number> = { s: 16, m: 20, l: 28, xl: 36 };
export const LINE_HEIGHT = 1.25;

/** The fonts of DESIGN.md (handwriting only for short text on a drawing, like labels on paper). */
export const FONT_FAMILY: Record<Font, string> = {
  hand: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive",
  body: "'Nunito', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif",
  code: "'JetBrains Mono', ui-monospace, 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', monospace",
};

export interface Point {
  x: number;
  y: number;
}
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

const num = (v: unknown, fallback = 0) => (typeof v === 'number' && Number.isFinite(v) ? v : fallback);

/** The box of a shape or a text element. */
export function boxOf(el: Pick<DrawingElement, 'geometry'>): Rect {
  const g = el.geometry;
  return { x: num(g.x), y: num(g.y), w: Math.max(0, num(g.w)), h: Math.max(0, num(g.h)) };
}

/** The points of a stroke or a connector, as [x, y, pressure]. */
export function pointsOf(el: Pick<DrawingElement, 'geometry'>): [number, number, number][] {
  const raw = el.geometry.points;
  if (!Array.isArray(raw)) return [];
  const out: [number, number, number][] = [];
  for (const p of raw) {
    if (Array.isArray(p) && p.length >= 2) out.push([num(p[0]), num(p[1]), p.length > 2 ? num(p[2], 0.5) : 0.5]);
  }
  return out;
}

/** One end of a connector. */
export type End = { element: string; side: Side } | { point: [number, number] };
export interface Binding {
  from: End;
  to: End;
  route: Route;
}

function endOf(v: unknown, fallback: [number, number]): End {
  if (v && typeof v === 'object') {
    const o = v as Record<string, unknown>;
    if (typeof o.element === 'string') return { element: o.element, side: pick(o.side, ['n', 'e', 's', 'w', 'auto'] as const, 'auto') };
    if (Array.isArray(o.point) && o.point.length === 2) return { point: [num(o.point[0]), num(o.point[1])] };
  }
  return { point: fallback };
}

/** A connector's binding; its stored points stand in for an end that names nothing usable. */
export function bindingOf(el: Pick<DrawingElement, 'binding' | 'geometry'>): Binding {
  const pts = pointsOf(el);
  const first: [number, number] = pts.length ? [pts[0][0], pts[0][1]] : [0, 0];
  const last: [number, number] = pts.length ? [pts[pts.length - 1][0], pts[pts.length - 1][1]] : first;
  const b = el.binding;
  return {
    from: endOf(b.from, first),
    to: endOf(b.to, last),
    route: b.route === 'elbow' ? 'elbow' : 'straight',
  };
}

export const boundTo = (end: End): string | null => ('element' in end ? end.element : null);

/** The element as written back (`api.drawingsApply`). */
export function toInput(el: DrawingElement): ElementInput {
  return {
    id: el.id,
    kind: el.kind,
    shape: el.shape,
    sortKey: el.sortKey,
    groupId: el.groupId,
    geometry: el.geometry,
    style: el.style,
    text: el.text,
    binding: el.binding,
    deleted: el.deleted,
  };
}

/** A new element id (UUID v4, D104). */
export const newId = (): string => crypto.randomUUID();

/** A random rough.js seed. */
export const newSeed = (): number => Math.floor(Math.random() * 2 ** 31);

/** Whether the element can hold text inside (shapes) or on it (connectors). */
export const holdsText = (el: Pick<DrawingElement, 'kind'>) => el.kind === 'shape' || el.kind === 'connector' || el.kind === 'text';
