import { describe, expect, it } from 'vitest';
import { INK, roughPaths } from './rough';

/** The numbers of a path's data, as [x, y] pairs. */
const points = (d: string) => {
  const n = (d.match(/-?\d+(?:\.\d+)?(?:e-?\d+)?/g) ?? []).map(Number);
  return Array.from({ length: n.length / 2 }, (_, i) => [n[2 * i], n[2 * i + 1]]);
};

describe('roughPaths', () => {
  const line = (key: string, clean?: boolean) => roughPaths(key, (g) => [g.line(0, 0, 100, 0, { ...INK, seed: 3 })], clean);

  it('draws a wobbly double stroke by default (paper, night)', () => {
    const paths = line('test:line');
    expect(paths).toHaveLength(1);
    expect(paths[0].strokeWidth).toBe(2);
    // Two strokes, and they leave the line.
    expect(paths[0].d.match(/M/g)).toHaveLength(2);
    expect(points(paths[0].d).some(([, y]) => Math.abs(y) > 0.1)).toBe(true);
  });

  it('draws one exact, finer stroke in a clean theme', () => {
    const paths = line('test:line', true);
    expect(paths).toHaveLength(1);
    expect(paths[0].strokeWidth).toBe(1.5);
    expect(paths[0].d.match(/M/g)).toHaveLength(1);
    expect(points(paths[0].d).every(([, y]) => Math.abs(y) < 1e-9)).toBe(true);
  });

  it('caches each style on its own', () => {
    const sketch = line('test:cache');
    const clean = line('test:cache', true);
    expect(clean).not.toBe(sketch);
    expect(line('test:cache')).toBe(sketch);
    expect(line('test:cache', true)).toBe(clean);
  });

  it('keeps the options of methods whose options come later (arc, circle)', () => {
    const [arc] = roughPaths('test:arc', (g) => [g.arc(50, 50, 40, 40, 0, Math.PI, false, { ...INK, seed: 4, strokeWidth: 4 })], true);
    expect(arc.strokeWidth).toBe(3);
    const [circle] = roughPaths('test:circle', (g) => [g.circle(10, 10, 8, { ...INK, seed: 5, fill: 'currentColor', fillStyle: 'solid' })], true);
    expect(circle.fill).toBe('currentColor');
  });
});
