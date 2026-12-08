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
  chevronUp: (g) => [g.linearPath([[6, 15], [12, 8.5], [18, 15]], o(78))],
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
  /** Sync (a cloud): signing in to sync, in the boards menu. */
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
  /** Calendar page (task dates): two binder rings, a header rule, two day marks. */
  calendar: (g) => [
    g.rectangle(3.5, 5, 17, 15.5, o(56)),
    g.line(4, 9.5, 20, 9.5, o(57, { strokeWidth: 1.5 })),
    g.line(8, 2.5, 8, 6.5, o(58)),
    g.line(16, 2.5, 16, 6.5, o(59)),
    g.line(7.5, 13.5, 9.5, 13.5, o(60, { strokeWidth: 1.5 })),
    g.line(14.5, 16.5, 16.5, 16.5, o(61, { strokeWidth: 1.5 })),
  ],
  // Custom field kinds (Settings → Fields, the task panel).
  /** Text field: lines of writing. */
  text: (g) => [
    g.line(4, 6.5, 20, 6.5, o(62)),
    g.line(4, 12, 20, 12, o(63)),
    g.line(4, 17.5, 13, 17.5, o(64)),
  ],
  /** Number field: a hash sign. */
  number: (g) => [
    g.line(10, 4, 8, 20, o(65)),
    g.line(16, 4, 14, 20, o(66)),
    g.line(4.5, 9, 20, 9, o(67)),
    g.line(4, 15, 19.5, 15, o(68)),
  ],
  /** Select field: a circled chevron. */
  select: (g) => [g.circle(12, 12, 17, o(69)), g.linearPath([[8, 10.5], [12, 14.5], [16, 10.5]], o(70))],
  /** Multi-select field: two tags. */
  tags: (g) => [
    g.polygon([[3.5, 6], [12, 6], [16, 10], [12, 14], [3.5, 14]], o(71)),
    g.linearPath([[8, 17.5], [15, 17.5], [19, 13.5], [16.5, 11]], o(72, { strokeWidth: 1.5 })),
    g.circle(7, 10, 1.5, o(73, { fill: 'currentColor', fillStyle: 'solid', strokeWidth: 1 })),
  ],
  /** Checkbox field: a ticked box. */
  checkbox: (g) => [g.rectangle(4, 4, 16, 16, o(74)), g.linearPath([[7.5, 12], [10.5, 15.5], [16.5, 8]], o(75))],
  /** URL field: two chain links. */
  link: (g) => [
    g.path('M10.5 13.5 C8.5 11.5 9 9.5 10.5 8 L13 5.5 C14.8 3.7 17.5 3.8 19 5.3 C20.4 6.8 20.4 9.4 18.6 11 L17 12.6', o(76)),
    g.path('M13.5 10.5 C15.5 12.5 15 14.5 13.5 16 L11 18.5 C9.2 20.3 6.5 20.2 5 18.7 C3.6 17.2 3.6 14.6 5.4 13 L7 11.4', o(77)),
  ],
  /** A shared project: two people, one behind the other. */
  people: (g) => [
    g.circle(9, 8, 6.5, o(79)),
    g.path('M3 20.5 C3.5 15.5 6 14 9 14 C12 14 14.5 15.5 15 20.5', o(80)),
    g.path('M15 4.2 C17.6 3.8 19.6 5.8 19.2 8.2 C18.9 10 17.4 11.2 15.6 11.2', o(81, { strokeWidth: 1.5 })),
    g.path('M17 14 C19.5 14.3 21 16 21.2 19.5', o(82, { strokeWidth: 1.5 })),
  ],
  /** An invitation: an envelope. */
  mail: (g) => [g.rectangle(3, 5.5, 18, 13, o(83)), g.linearPath([[3.5, 6.5], [12, 13], [20.5, 6.5]], o(84))],
  /** Notifications: a bell with its rim and clapper. */
  bell: (g) => [
    g.path('M6 17 L6.2 11 C6.4 7.2 8.8 5 12 5 C15.2 5 17.6 7.2 17.8 11 L18 17', o(91)),
    g.line(3.5, 17.5, 20.5, 17.5, o(92)),
    g.path('M9.8 19.8 C10.4 21.4 13.6 21.4 14.2 19.8', o(93, { strokeWidth: 1.5 })),
    g.line(12, 2.8, 12, 5, o(94, { strokeWidth: 1.5 })),
  ],
  /** A task's priority: a pennant on its pole. */
  flag: (g) => [
    g.line(6, 3, 6, 21, o(95)),
    g.polygon([[6.5, 4], [19, 7.5], [6.5, 12.5]], o(96)),
  ],
  /** The same pennant, inked and filled with the current colour (a task's priority on its card: the colour is it). */
  pennant: (g) => [
    g.line(5, 2.5, 5, 21.5, o(95, { stroke: 'var(--wd-color-ink)' })),
    g.polygon(
      [[5.5, 3], [21, 8.5], [5.5, 14.5]],
      o(96, { stroke: 'var(--wd-color-ink)', roughness: 0.4, fill: 'currentColor', fillStyle: 'solid' }),
    ),
  ],
  /** Upload an image: an arrow out of a tray. */
  upload: (g) => [
    g.linearPath([[4, 15], [4, 20], [20, 20], [20, 15]], o(97)),
    g.line(12, 16, 12, 4, o(98)),
    g.linearPath([[7.5, 8.5], [12, 4], [16.5, 8.5]], o(99)),
  ],
  // Drawing tools (Drawings module).
  /** Pan: an open hand. */
  hand: (g) => [
    g.linearPath([[8, 13], [8, 6], [10, 4.5], [12, 6], [12, 12]], o(100)),
    g.linearPath([[12, 6], [12, 4], [14, 3], [16, 4.5], [16, 12]], o(101)),
    g.linearPath([[16, 7], [18, 6], [19.5, 7.5], [19, 15], [16, 20.5], [10, 20.5], [6, 15.5], [4.5, 12.5], [6.5, 11.5], [8, 13]], o(102)),
  ],
  /** Select: an arrow pointer. */
  pointer: (g) => [g.polygon([[6, 3.5], [18, 13], [12.5, 13.5], [15.5, 20], [13, 21], [10, 14.5], [6, 18]], o(103))],
  square: (g) => [g.rectangle(4.5, 5.5, 15, 13, o(104))],
  diamond: (g) => [g.polygon([[12, 3.5], [20.5, 12], [12, 20.5], [3.5, 12]], o(105))],
  circle: (g) => [g.ellipse(12, 12, 16, 15, o(106))],
  /** Arrow tool: a line ending in a head. */
  arrowRight: (g) => [g.line(4, 18, 19, 6, o(107)), g.linearPath([[12, 5.5], [19.5, 5.5], [19, 13]], o(108))],
  line: (g) => [g.line(4.5, 19, 19.5, 5, o(109))],
  /** Highlighter: a chisel marker over a swash. */
  highlighter: (g) => [
    g.polygon([[13, 4], [19.5, 10.5], [12, 18], [6, 18], [6, 12]], o(110)),
    g.line(6, 12, 12, 18, o(111, { strokeWidth: 1.5 })),
    g.line(3.5, 21, 20.5, 21, o(112, { strokeWidth: 2.5 })),
  ],
  /** Eraser: a tilted block. */
  eraser: (g) => [
    g.polygon([[9, 19.5], [3.5, 14], [13, 4.5], [20, 11.5], [12, 19.5]], o(113)),
    g.line(8.5, 9, 15.5, 16, o(114, { strokeWidth: 1.5 })),
    g.line(12, 20, 20.5, 20, o(115, { strokeWidth: 1.5 })),
  ],
  /** More shapes: a triangle, a circle and a square. */
  shapes: (g) => [
    g.polygon([[7, 3.5], [11.5, 10.5], [2.5, 10.5]], o(116, { strokeWidth: 1.5 })),
    g.circle(17, 7.5, 7, o(117, { strokeWidth: 1.5 })),
    g.rectangle(4, 14, 16, 6.5, o(118, { strokeWidth: 1.5 })),
  ],
  undo: (g) => [g.curve([[5, 10], [11, 6], [17, 7.5], [19.5, 13], [16, 18.5]], o(119)), g.linearPath([[4.5, 4.5], [5, 10], [10.5, 10.5]], o(120))],
  redo: (g) => [g.curve([[19, 10], [13, 6], [7, 7.5], [4.5, 13], [8, 18.5]], o(121)), g.linearPath([[19.5, 4.5], [19, 10], [13.5, 10.5]], o(122))],
  minus: (g) => [g.line(4, 12, 20, 12, o(123))],
  lock: (g) => [g.rectangle(5, 11, 14, 9.5, o(124)), g.curve([[8, 11], [8, 5.5], [12, 4], [16, 5.5], [16, 11]], o(125))],
  /** The list beside the sheet: a panel with its left column. */
  sidebar: (g) => [g.rectangle(3.5, 4.5, 17, 15, o(126)), g.line(9.5, 4.5, 9.5, 19.5, o(127))],
  /** Fit to content: four corners. */
  fit: (g) => [
    g.linearPath([[4, 9], [4, 4], [9, 4]], o(128)),
    g.linearPath([[15, 4], [20, 4], [20, 9]], o(129)),
    g.linearPath([[20, 15], [20, 20], [15, 20]], o(130)),
    g.linearPath([[9, 20], [4, 20], [4, 15]], o(131)),
  ],
  /** Snap to grid: a 3 × 3 grid of dots. */
  grid: (g) => [6, 12, 18].flatMap((y, i) => [6, 12, 18].map((x, j) => g.circle(x, y, 2.5, o(132 + i * 3 + j, { fill: 'currentColor', fillStyle: 'solid' })))),
  /** Bring to front: a box rising over another. */
  toFront: (g) => [g.rectangle(9, 9, 11, 11, o(141, { strokeWidth: 1.5 })), g.rectangle(4, 4, 11, 11, o(142, { fill: 'currentColor', fillStyle: 'hachure', hachureGap: 3 }))],
  /** Send to back: a box under another. */
  toBack: (g) => [g.rectangle(4, 4, 11, 11, o(143, { fill: 'currentColor', fillStyle: 'hachure', hachureGap: 3 })), g.rectangle(9, 9, 11, 11, o(144, { strokeWidth: 1.5 }))],
  /** A sheet with a rising bar chart: the Report module. */
  report: (g) => [
    g.rectangle(4, 4, 16, 16, o(145)),
    g.line(8.5, 16.5, 8.5, 12.5, o(146)),
    g.line(12, 16.5, 12, 8.5, o(147)),
    g.line(15.5, 16.5, 15.5, 10.5, o(148)),
  ],
  /** A wrench: the Tools module. Its jaw opens up and to the right, the handle runs down to the left. */
  tools: (g) => [
    g.arc(15.5, 8.5, 10, 10, 0, Math.PI * 1.5, false, o(149)),
    g.line(11.9, 12.1, 4.5, 19.5, o(150, { strokeWidth: 3 })),
  ],
} satisfies Record<string, (g: RoughGenerator) => Drawable[]>;

export type IconName = keyof typeof ICONS;

export function Icon({ name, className }: { name: IconName; className?: string }) {
  return <RoughSvg id={`icon:${name}`} viewBox={[24, 24]} draw={ICONS[name]} className={cn('size-5', className)} />;
}
