// Hand-drawn icons: rough.js strokes at the border's stroke width (DESIGN.md → Don'ts: no emoji, no icon font).
import type { RoughGenerator } from 'roughjs/bin/generator';
import type { Drawable } from 'roughjs/bin/core';
import { cn } from '@/lib/cn';
import { INK, RoughSvg } from './rough';

const o = (seed: number, extra: object = {}) => ({ ...INK, roughness: 0.7, strokeWidth: 2, seed, ...extra });

const ICONS = {
  plus: (g) => [g.line(12, 4, 12, 20, o(1)), g.line(4, 12, 20, 12, o(2))],
  close: (g) => [g.line(5, 5, 19, 19, o(3)), g.line(19, 5, 5, 19, o(4))],
  search: (g) => [g.circle(10, 10, 12, o(5)), g.line(14.5, 14.5, 20, 20, o(6))],
  trash: (g) => [
    g.line(4, 6.5, 20, 6.5, o(7)),
    g.linearPath([[9, 6], [9.5, 3.5], [14.5, 3.5], [15, 6]], o(8)),
    g.linearPath([[6, 7], [7.5, 20.5], [16.5, 20.5], [18, 7]], o(9)),
    g.line(10.5, 10, 10.5, 17, o(10, { strokeWidth: 1.5 })),
    g.line(13.5, 10, 13.5, 17, o(11, { strokeWidth: 1.5 })),
  ],
  settings: (g) => [
    g.line(3, 6, 21, 6, o(12)),
    g.line(3, 12, 21, 12, o(13)),
    g.line(3, 18, 21, 18, o(14)),
    g.circle(8, 6, 4.5, o(15, { fill: 'var(--wd-color-surface)', fillStyle: 'solid' })),
    g.circle(15, 12, 4.5, o(16, { fill: 'var(--wd-color-surface)', fillStyle: 'solid' })),
    g.circle(10, 18, 4.5, o(17, { fill: 'var(--wd-color-surface)', fillStyle: 'solid' })),
  ],
  board: (g) => [
    g.rectangle(3, 4, 18, 16, o(18)),
    g.line(9, 5, 9, 19, o(19, { strokeWidth: 1.5 })),
    g.line(15, 5, 15, 19, o(20, { strokeWidth: 1.5 })),
    g.line(5, 8, 7.5, 8, o(21, { strokeWidth: 1.5 })),
    g.line(11, 8, 13.5, 8, o(22, { strokeWidth: 1.5 })),
    g.line(11, 11.5, 13.5, 11.5, o(23, { strokeWidth: 1.5 })),
  ],
  restore: (g) => [
    g.arc(12, 13, 14, 14, Math.PI * 1.1, Math.PI * 2.75, false, o(24)),
    g.linearPath([[3.5, 7], [5.5, 11.5], [10, 9.5]], o(25)),
  ],
  external: (g) => [
    g.linearPath([[11, 5], [5, 5], [5, 19], [19, 19], [19, 13]], o(26)),
    g.line(11, 13, 20, 4, o(27)),
    g.linearPath([[14, 4], [20, 4], [20, 10]], o(28)),
  ],
  more: (g) => [
    g.circle(5.5, 12, 3, o(29, { fill: 'currentColor', fillStyle: 'solid' })),
    g.circle(12, 12, 3, o(30, { fill: 'currentColor', fillStyle: 'solid' })),
    g.circle(18.5, 12, 3, o(31, { fill: 'currentColor', fillStyle: 'solid' })),
  ],
  check: (g) => [g.linearPath([[4, 12.5], [9.5, 18], [20, 5.5]], o(32))],
  chevron: (g) => [g.linearPath([[6, 9], [12, 15.5], [18, 9]], o(33))],
  filter: (g) => [g.polygon([[3.5, 5], [20.5, 5], [14, 12.5], [14, 19], [10, 20.5], [10, 12.5]], o(34))],
  copy: (g) => [g.rectangle(8, 8, 12, 12, o(35)), g.linearPath([[16, 5], [16, 4], [4, 4], [4, 16], [5, 16]], o(36))],
  update: (g) => [
    g.line(12, 3.5, 12, 14.5, o(37)),
    g.linearPath([[7.5, 10.5], [12, 15], [16.5, 10.5]], o(38)),
    g.linearPath([[4, 15], [4, 20], [20, 20], [20, 15]], o(39)),
  ],
  pencil: (g) => [
    g.polygon([[15.5, 4], [20, 8.5], [9, 19.5], [4, 20], [4.5, 15]], o(40)),
    g.line(13, 6.5, 17.5, 11, o(41, { strokeWidth: 1.5 })),
  ],
  /** Sync (sidebar indicator). */
  cloud: (g) => [
    g.path('M7 18.5 C3.5 18.5 2.5 14.5 5.2 13 C4.6 9.5 8.2 7.8 10.6 9.4 C11.6 5.6 17.6 5.8 18.1 10.4 C21.6 10.8 22 16 18.6 18.5 Z', o(42)),
  ],
  /** Notes module: a page with a folded corner and two text lines. */
  note: (g) => [
    g.linearPath([[14.5, 3], [5, 3], [5, 21], [19, 21], [19, 7.5]], o(43)),
    g.linearPath([[14.5, 3], [14.5, 7.5], [19, 7.5], [14.5, 3]], o(44, { strokeWidth: 1.5 })),
    g.line(8, 12, 16, 12, o(45, { strokeWidth: 1.5 })),
    g.line(8, 16, 13.5, 16, o(46, { strokeWidth: 1.5 })),
  ],
  /** Push pin (pinned notes). */
  pin: (g) => [
    g.line(8, 3.5, 16, 3.5, o(47)),
    g.linearPath([[10, 4], [10, 9.5], [6.5, 13.5], [17.5, 13.5], [14, 9.5], [14, 4]], o(48)),
    g.line(12, 14, 12, 21, o(49)),
  ],
  /** Arrow into a tray (import files). */
  import: (g) => [
    g.line(12, 3.5, 12, 14.5, o(50)),
    g.linearPath([[7.5, 10.5], [12, 15], [16.5, 10.5]], o(51)),
    g.linearPath([[4, 15], [4, 20], [20, 20], [20, 15]], o(52)),
  ],
  /** Arrow out of a tray (export a file). */
  export: (g) => [
    g.line(12, 15, 12, 4, o(53)),
    g.linearPath([[7.5, 8], [12, 3.5], [16.5, 8]], o(54)),
    g.linearPath([[4, 15], [4, 20], [20, 20], [20, 15]], o(55)),
  ],
} satisfies Record<string, (g: RoughGenerator) => Drawable[]>;

export type IconName = keyof typeof ICONS;

export function Icon({ name, className }: { name: IconName; className?: string }) {
  return <RoughSvg id={`icon:${name}`} viewBox={[24, 24]} draw={ICONS[name]} className={cn('size-5', className)} />;
}
