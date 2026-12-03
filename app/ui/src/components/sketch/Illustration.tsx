// Small hand-drawn illustrations for empty / error / loading states (≈ 96px, rough.js, fixed seeds).
import type { RoughGenerator } from 'roughjs/bin/generator';
import type { Drawable } from 'roughjs/bin/core';
import { cn } from '@/lib/cn';
import { INK, RoughSvg } from './rough';

const o = (seed: number, extra: object = {}) => ({ ...INK, seed, ...extra });
const swash = (color: string, seed: number) => o(seed, { stroke: 'none', fill: `var(--wd-color-highlight-${color})`, fillStyle: 'solid' });

const DRAWINGS = {
  /** Open notebook with ruled lines and a highlighted first line. */
  notebook: (g) => [
    g.rectangle(14, 30, 34, 7, swash('yellow', 101)),
    g.polygon([[8, 16], [50, 12], [50, 86], [8, 88]], o(102)),
    g.polygon([[50, 12], [92, 16], [92, 88], [50, 86]], o(103)),
    g.line(14, 34, 44, 33, o(104, { strokeWidth: 1.5 })),
    g.line(14, 46, 44, 45, o(105, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.line(14, 58, 40, 57, o(106, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.line(56, 34, 86, 35, o(107, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.line(56, 46, 80, 47, o(108, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.linearPath([[70, 62], [74, 70], [82, 71], [76, 76], [78, 84], [70, 79], [62, 84], [64, 76], [58, 71], [66, 70], [70, 62]], o(109, { strokeWidth: 1.5 })),
  ],
  /** Trash can with sparkles (empty trash). */
  trash: (g) => [
    g.ellipse(50, 30, 52, 12, swash('green', 111)),
    g.line(20, 26, 80, 26, o(112)),
    g.linearPath([[40, 25], [42, 16], [58, 16], [60, 25]], o(113)),
    g.polygon([[26, 28], [74, 28], [68, 88], [32, 88]], o(114)),
    g.line(42, 38, 43, 78, o(115, { strokeWidth: 1.5 })),
    g.line(58, 38, 57, 78, o(116, { strokeWidth: 1.5 })),
    g.line(88, 12, 88, 24, o(117, { strokeWidth: 1.5 })),
    g.line(82, 18, 94, 18, o(118, { strokeWidth: 1.5 })),
    g.line(10, 44, 10, 52, o(119, { strokeWidth: 1.5 })),
    g.line(6, 48, 14, 48, o(120, { strokeWidth: 1.5 })),
  ],
  /** Magnifier over a blank card (no search results). */
  search: (g) => [
    g.rectangle(10, 18, 54, 66, o(121, { stroke: 'var(--wd-color-ink-faint)' })),
    g.line(18, 32, 52, 31, o(122, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.line(18, 44, 46, 44, o(123, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.circle(60, 52, 34, swash('blue', 124)),
    g.circle(60, 52, 34, o(125)),
    g.line(72, 64, 90, 84, o(126, { strokeWidth: 3 })),
  ],
  /** Broken pencil and a scribble (errors). */
  error: (g) => [
    g.ellipse(50, 80, 70, 10, swash('pink', 131)),
    g.polygon([[12, 60], [44, 40], [48, 47], [16, 67]], o(132)),
    g.polygon([[12, 60], [16, 67], [6, 70]], o(133, { fill: 'currentColor', fillStyle: 'solid' })),
    g.polygon([[56, 36], [86, 18], [90, 25], [60, 43]], o(134)),
    g.linearPath([[44, 40], [50, 38], [48, 44], [56, 36]], o(135, { strokeWidth: 1.5 })),
    g.linearPath([[48, 47], [54, 45], [52, 50], [60, 43]], o(136, { strokeWidth: 1.5 })),
    g.curve([[60, 64], [68, 58], [72, 68], [80, 60], [84, 70], [92, 62]], o(137, { strokeWidth: 1.5 })),
  ],
  /** A page with a folded corner, a highlighted title line and a pencil (notes). */
  page: (g) => [
    g.rectangle(20, 22, 38, 8, swash('yellow', 151)),
    g.linearPath([[64, 8], [12, 8], [12, 92], [84, 92], [84, 28]], o(152)),
    g.linearPath([[64, 8], [64, 28], [84, 28], [64, 8]], o(153, { strokeWidth: 1.5 })),
    g.line(20, 29, 56, 28, o(154, { strokeWidth: 1.5 })),
    g.line(20, 44, 74, 44, o(155, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.line(20, 56, 70, 57, o(156, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.line(20, 68, 54, 68, o(157, { strokeWidth: 1.5, stroke: 'var(--wd-color-ink-faint)' })),
    g.polygon([[62, 82], [88, 54], [95, 60], [69, 88]], o(158, { fill: 'var(--wd-color-surface)', fillStyle: 'solid' })),
    g.polygon([[62, 82], [69, 88], [58, 92]], o(159, { fill: 'currentColor', fillStyle: 'solid' })),
  ],
  /** A spiral being drawn (loading). */
  spiral: (g) => [
    g.curve(
      Array.from({ length: 34 }, (_, i) => {
        const a = i * 0.55;
        const r = 4 + i * 1.15;
        return [50 + r * Math.cos(a), 50 + r * Math.sin(a)] as [number, number];
      }),
      o(141, { roughness: 0.5 }),
    ),
  ],
} satisfies Record<string, (g: RoughGenerator) => Drawable[]>;

export type IllustrationName = keyof typeof DRAWINGS;

export function Illustration({ name, className }: { name: IllustrationName; className?: string }) {
  return (
    <RoughSvg
      id={`illustration:${name}`}
      viewBox={[100, 100]}
      draw={DRAWINGS[name]}
      className={cn('h-24 w-24 text-ink', name === 'spiral' && 'draw-loop', className)}
    />
  );
}
