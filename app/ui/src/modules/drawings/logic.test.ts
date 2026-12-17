import { describe, expect, it } from 'vitest';
import type { DrawingElement } from '@/lib/api';
import { between, isValidKey, keysAfter, keysBefore } from './sortkey';
import { distToSegment, simplify, spanRect, rectUnion, strokeToStore, STROKE_MAX_POINTS, STROKE_MAX_BYTES } from './geometry';
import { connectorPath, elbow, facingSide, midpoint, tidy } from './routing';
import { bindTarget, hits, textTarget, topHit } from './hit';
import { bindingOf, styleOf, DEFAULT_STYLE } from './model';
import { layoutText } from './textLayout';
import { resizeBox } from './editor/Canvas';

const el = (over: Partial<DrawingElement>): DrawingElement => ({
  id: 'x',
  kind: 'shape',
  shape: 'rect',
  sortKey: 'V',
  groupId: '',
  geometry: { x: 0, y: 0, w: 100, h: 50 },
  style: {},
  text: '',
  binding: {},
  createdAt: 0,
  updatedAt: 0,
  deleted: false,
  ...over,
});

describe('sort keys (as crates/core/src/sortkey.rs makes them)', () => {
  it('makes valid keys strictly between their neighbours', () => {
    expect(between(null, null)).toBe('V');
    expect(between('V', null) > 'V').toBe(true);
    expect(between(null, 'V') < 'V').toBe(true);
    const k = between('V', 'W');
    expect(k > 'V' && k < 'W').toBe(true);
    let lo = 'V';
    for (let i = 0; i < 50; i++) {
      const next = between(lo, 'W');
      expect(next > lo && next < 'W' && isValidKey(next)).toBe(true);
      lo = next;
    }
    expect(() => between('W', 'V')).toThrow();
    expect(isValidKey('V0')).toBe(false);
  });

  it('makes runs of keys above and below a key', () => {
    const up = keysAfter('V', 3);
    expect(up).toEqual([...up].sort());
    expect(up[0] > 'V').toBe(true);
    const down = keysBefore('V', 3);
    expect(down).toEqual([...down].sort());
    expect(down[2] < 'V').toBe(true);
  });
});

describe('geometry', () => {
  it('simplifies a freehand line but keeps its corners', () => {
    const line = Array.from({ length: 50 }, (_, i) => [i, i < 25 ? 0 : i - 25, 0.5]);
    const kept = simplify(line, 0.5);
    expect(kept.length).toBe(3);
    expect(kept[1][0]).toBe(25);
  });

  it('stores a freehand stroke with the points it was drawn with, unless it is too big', () => {
    // Straight runs: simplifying would leave the corners only, which perfect-freehand then draws with cut corners.
    const w = Array.from({ length: 200 }, (_, i) => [i, i % 100 < 50 ? i % 50 : 50 - (i % 50), 0.5]);
    expect(strokeToStore(w)).toEqual(w);
    const long = Array.from({ length: STROKE_MAX_POINTS * 3 }, (_, i) => [1000000 + i / 3, 1000000 + Math.sin(i / 40) * 30, 0.5]);
    const stored = strokeToStore(long);
    expect(stored.length).toBeLessThanOrEqual(STROKE_MAX_POINTS);
    expect(JSON.stringify(stored).length).toBeLessThanOrEqual(STROKE_MAX_BYTES);
    expect(stored[0]).toEqual(long[0]);
    expect(stored[stored.length - 1]).toEqual(long[long.length - 1]);
  });

  it('measures and boxes', () => {
    expect(distToSegment({ x: 5, y: 5 }, { x: 0, y: 0 }, { x: 10, y: 0 })).toBe(5);
    expect(spanRect({ x: 10, y: 10 }, { x: 0, y: 5 })).toEqual({ x: 0, y: 5, w: 10, h: 5 });
    expect(rectUnion([{ x: 0, y: 0, w: 1, h: 1 }, { x: 5, y: 5, w: 1, h: 1 }])).toEqual({ x: 0, y: 0, w: 6, h: 6 });
  });

  it('resizes a box from a handle, keeping proportions with Shift', () => {
    const r = { x: 0, y: 0, w: 100, h: 50 };
    expect(resizeBox(r, 'se', { x: 200, y: 60 }, false)).toEqual({ x: 0, y: 0, w: 200, h: 60 });
    expect(resizeBox(r, 'se', { x: 200, y: 60 }, true)).toEqual({ x: 0, y: 0, w: 200, h: 100 });
    // Dragged past the opposite edge: the box flips, never negative.
    expect(resizeBox(r, 'e', { x: -20, y: 0 }, false)).toEqual({ x: -20, y: 0, w: 20, h: 50 });
  });
});

describe('routing (D105)', () => {
  const a = el({ id: 'a', geometry: { x: 0, y: 0, w: 100, h: 50 } });
  const b = el({ id: 'b', geometry: { x: 300, y: 200, w: 100, h: 50 } });
  const all = new Map([a, b].map((e) => [e.id, e]));
  const lookup = (id: string) => all.get(id);

  it('aims a straight connector at the other shape, a gap off the outlines', () => {
    const c = el({ id: 'c', kind: 'connector', shape: '', binding: { from: { element: 'a' }, to: { element: 'b' }, route: 'straight' } });
    const p = connectorPath(c, lookup)!;
    expect(p).toHaveLength(2);
    // The line from centre to centre leaves a through its bottom edge and enters b through its top edge.
    expect(p[0].y).toBeGreaterThan(50);
    expect(p[0].x).toBeGreaterThan(50);
    expect(p[1].y).toBeLessThan(200);
    expect(p[1].x).toBeLessThan(350);
  });

  it('runs an elbow connector at right angles out of the facing sides', () => {
    expect(facingSide({ x: 0, y: 0, w: 100, h: 50 }, { x: 350, y: 225 })).toBe('e');
    const c = el({ id: 'c', kind: 'connector', shape: '', binding: { from: { element: 'a' }, to: { element: 'b' }, route: 'elbow' } });
    const p = connectorPath(c, lookup)!;
    for (let i = 1; i < p.length; i++) expect(p[i].x === p[i - 1].x || p[i].y === p[i - 1].y).toBe(true);
    expect(p[0].y).toBe(25);
    expect(p[p.length - 1].y).toBe(225);
  });

  it('is not drawn when a bound shape is gone, and keeps free ends where they are', () => {
    const c = el({ id: 'c', kind: 'connector', shape: '', binding: { from: { element: 'a' }, to: { element: 'gone' } } });
    expect(connectorPath(c, lookup)).toBeNull();
    const free = el({ id: 'f', kind: 'connector', shape: '', binding: { from: { point: [0, 0] }, to: { point: [10, 0] } } });
    expect(connectorPath(free, lookup)).toEqual([{ x: 0, y: 0 }, { x: 10, y: 0 }]);
  });

  it('tidies paths and finds their middle', () => {
    expect(tidy([{ x: 0, y: 0 }, { x: 5, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 0 }])).toEqual([{ x: 0, y: 0 }, { x: 10, y: 0 }]);
    expect(elbow({ x: 0, y: 0 }, 'e', { x: 100, y: 100 }, 'w').length).toBeGreaterThanOrEqual(4);
    expect(midpoint([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }])).toEqual({ x: 10, y: 0 });
  });

  it('reads missing binding parts from the stored points', () => {
    const c = el({ kind: 'connector', shape: '', geometry: { points: [[1, 2], [3, 4]] }, binding: {} });
    expect(bindingOf(c)).toEqual({ from: { point: [1, 2] }, to: { point: [3, 4] }, route: 'straight' });
  });
});

describe('hit tests', () => {
  it('picks an empty frame by its outline, a filled one anywhere inside', () => {
    const frame = el({ id: 'frame' });
    expect(hits(frame, { x: 50, y: 25 }, 4)).toBe(false);
    expect(hits(frame, { x: 1, y: 25 }, 4)).toBe(true);
    const filled = el({ id: 'filled', style: { fill: 'yellow' } });
    expect(hits(filled, { x: 50, y: 25 }, 4)).toBe(true);
  });

  it('finds the topmost element and what a connector end can bind to', () => {
    const under = el({ id: 'under', style: { fill: 'blue' } });
    const over = el({ id: 'over', sortKey: 'W', style: { fill: 'pink' } });
    expect(topHit([under, over], { x: 50, y: 25 }, 4, new Map())?.id).toBe('over');
    expect(bindTarget([under, over], { x: 50, y: 25 }, null)?.id).toBe('over');
    const stroke = el({ id: 's', kind: 'stroke', shape: 'pen', geometry: { points: [[0, 100, 0.5], [100, 100, 0.5]] } });
    expect(hits(stroke, { x: 50, y: 102 }, 2)).toBe(true);
    expect(hits(stroke, { x: 50, y: 120 }, 2)).toBe(false);
  });

  it('does not bind a connector to a shape that holds both its ends', () => {
    const frame = el({ id: 'frame', geometry: { x: 0, y: 0, w: 600, h: 400 } });
    const a = el({ id: 'a', sortKey: 'W', geometry: { x: 60, y: 60, w: 140, h: 80 } });
    const b = el({ id: 'b', sortKey: 'X', geometry: { x: 380, y: 260, w: 140, h: 80 } });
    const all = [frame, a, b];
    const [inA, inB, inFrame, outside] = [{ x: 130, y: 100 }, { x: 450, y: 300 }, { x: 300, y: 200 }, { x: 900, y: 200 }];
    // Drawn inside the frame, or inside a: free at both ends.
    expect(bindTarget(all, inFrame, { x: 300, y: 50 })).toBeNull();
    expect(bindTarget(all, inA, { x: 100, y: 80 })).toBeNull();
    // What is in the frame connects to its neighbours or to a free point, not to the frame.
    expect(bindTarget(all, inA, inB)?.id).toBe('a');
    expect(bindTarget(all, inB, inA)?.id).toBe('b');
    expect(bindTarget(all, inFrame, inA)).toBeNull();
    // From outside, the frame is what the end is bound to.
    expect(bindTarget(all, inFrame, outside)?.id).toBe('frame');
  });

  it('types in the shape around the pointer, filled or not, else on what is under it', () => {
    const frame = el({ id: 'frame', geometry: { x: 0, y: 0, w: 200, h: 100 } });
    const diamond = el({ id: 'diamond', shape: 'diamond', sortKey: 'W', geometry: { x: 300, y: 0, w: 200, h: 100 } });
    const note = el({ id: 'note', kind: 'text', shape: '', sortKey: 'X', geometry: { x: 20, y: 20, w: 40, h: 20 }, text: 'hi' });
    const stroke = el({ id: 's', kind: 'stroke', shape: 'pen', sortKey: 'Y', geometry: { points: [[100, 0, 0.5], [100, 100, 0.5]] } });
    const arrow = el({ id: 'a', kind: 'connector', shape: '', sortKey: 'Z', geometry: { points: [[0, 150], [200, 150]] } });
    const all = [frame, diamond, note, stroke, arrow];
    const paths = new Map([['a', [{ x: 0, y: 150 }, { x: 200, y: 150 }]]]);
    expect(textTarget(all, { x: 150, y: 50 }, 4, paths, true)?.id).toBe('frame');
    expect(textTarget(all, { x: 100, y: 50 }, 4, paths, true)?.id).toBe('frame'); // under a stroke
    expect(textTarget(all, { x: 30, y: 30 }, 4, paths, true)?.id).toBe('note');
    expect(textTarget(all, { x: 400, y: 50 }, 4, paths, true)?.id).toBe('diamond');
    expect(textTarget(all, { x: 310, y: 10 }, 4, paths, true)).toBeNull(); // the diamond's corner box
    expect(textTarget(all, { x: 100, y: 150 }, 4, paths, true)?.id).toBe('a');
    expect(textTarget(all, { x: 100, y: 150 }, 4, paths, false)).toBeNull();
  });
});

describe('model and text', () => {
  it('fills in every style key, ignoring values it does not know', () => {
    expect(styleOf(el({ style: { stroke: '#ff0000', width: 'l', roughness: 5 } }))).toEqual({ ...DEFAULT_STYLE, width: 'l' });
  });

  it('wraps text at word boundaries and breaks words longer than a line', () => {
    const t = layoutText('one two three', 'hand', 'm', 60);
    expect(t.lines.length).toBeGreaterThan(1);
    expect(t.lines.join(' ')).toBe('one two three');
    const long = layoutText('x'.repeat(40), 'hand', 'm', 50);
    expect(long.lines.every((l) => l.length <= 5)).toBe(true);
    expect(layoutText('a\nb', 'body', 's').lines).toEqual(['a', 'b']);
  });
});
