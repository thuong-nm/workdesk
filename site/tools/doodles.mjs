// Draws the website's icons and doodles with rough.js (fixed seeds, like the app's icons in
// app/ui/src/components/sketch/Icon.tsx) into one SVG sprite: site/assets/doodles.svg.
//
//   node site/tools/doodles.mjs        (needs `pnpm install` once: rough.js comes from app/ui/node_modules)
//
// Pages use a doodle with <svg class="ico"><use href="/assets/doodles.svg#board"/></svg>; strokes are
// `currentColor`, so a doodle takes the colour of the text around it, and keep their width at any size (DESIGN.md: one
// stroke width, 2px, 1.5px for small marks).
import { writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const roughPath = resolve(here, '../../app/ui/node_modules/roughjs/bundled/rough.esm.js');
const { default: rough } = await import(pathToFileURL(roughPath).href);
const g = rough.generator();

const o = (seed, extra = {}) => ({ roughness: 0.7, strokeWidth: 2, stroke: 'currentColor', seed, ...extra });
const thin = (seed, extra = {}) => o(seed, { strokeWidth: 1.5, ...extra });

// name → [viewBox width, viewBox height, drawables]
const DOODLES = {
  // Same strokes as the app's icons.
  board: [24, 24, [
    g.rectangle(3, 4, 18, 16, o(18)),
    g.line(9, 5, 9, 19, thin(19)),
    g.line(15, 5, 15, 19, thin(20)),
    g.line(5, 8, 7.5, 8, thin(21)),
    g.line(11, 8, 13.5, 8, thin(22)),
    g.line(11, 11.5, 13.5, 11.5, thin(23)),
  ]],
  search: [24, 24, [g.circle(10, 10, 12, o(5)), g.line(14.5, 14.5, 20, 20, o(6))]],
  trash: [24, 24, [
    g.line(4, 6.5, 20, 6.5, o(7)),
    g.linearPath([[9, 6], [9.5, 3.5], [14.5, 3.5], [15, 6]], o(8)),
    g.linearPath([[6, 7], [7.5, 20.5], [16.5, 20.5], [18, 7]], o(9)),
    g.line(10.5, 10, 10.5, 17, thin(10)),
    g.line(13.5, 10, 13.5, 17, thin(11)),
  ]],
  cloud: [24, 24, [
    g.path('M7 18.5 C3.5 18.5 2.5 14.5 5.2 13 C4.6 9.5 8.2 7.8 10.6 9.4 C11.6 5.6 17.6 5.8 18.1 10.4 C21.6 10.8 22 16 18.6 18.5 Z', o(42)),
  ]],
  external: [24, 24, [
    g.linearPath([[11, 5], [5, 5], [5, 19], [19, 19], [19, 13]], o(26)),
    g.line(11, 13, 20, 4, o(27)),
    g.linearPath([[14, 4], [20, 4], [20, 10]], o(28)),
  ]],
  download: [24, 24, [
    g.line(12, 3.5, 12, 14.5, o(37)),
    g.linearPath([[7.5, 10.5], [12, 15], [16.5, 10.5]], o(38)),
    g.linearPath([[4, 15], [4, 20], [20, 20], [20, 15]], o(39)),
  ]],
  check: [24, 24, [g.linearPath([[4, 12.5], [9.5, 18], [20, 5.5]], o(32))]],
  copy: [24, 24, [g.rectangle(8, 8, 12, 12, o(35)), g.linearPath([[16, 5], [16, 4], [4, 4], [4, 16], [5, 16]], o(36))]],

  // Website only.
  chat: [24, 24, [
    g.path('M4 5 L20 5 L20 15.5 L11.5 15.5 L7 19.5 L7 15.5 L4 15.5 Z', o(101)),
    g.line(7.5, 9, 16.5, 9, thin(102)),
    g.line(7.5, 12, 13.5, 12, thin(103)),
  ]],
  notebook: [24, 24, [
    g.rectangle(6, 3, 14, 18, o(111)),
    g.circle(6, 7.5, 3.2, thin(112)),
    g.circle(6, 12, 3.2, thin(113)),
    g.circle(6, 16.5, 3.2, thin(114)),
    g.line(10, 8, 17, 8, thin(115)),
    g.line(10, 11.5, 16, 11.5, thin(116)),
  ]],
  shield: [24, 24, [
    g.path('M12 3 L19.5 6 L19.5 11.5 C19.5 16 16.3 19.4 12 21 C7.7 19.4 4.5 16 4.5 11.5 L4.5 6 Z', o(121)),
    g.linearPath([[8.5, 12], [11, 14.5], [15.5, 9.5]], thin(122)),
  ]],
  code: [24, 24, [
    g.linearPath([[8, 7], [3, 12], [8, 17]], o(131)),
    g.linearPath([[16, 7], [21, 12], [16, 17]], o(132)),
    g.line(14, 5, 10, 19, thin(133)),
  ]],
  windows: [24, 24, [
    g.rectangle(3, 4, 18, 16, o(141)),
    g.line(12, 4.5, 12, 19.5, thin(142)),
    g.line(3.5, 12, 20.5, 12, thin(143)),
  ]],
  laptop: [24, 24, [
    g.rectangle(5, 5, 14, 10, o(151)),
    g.linearPath([[2.5, 19.5], [4.5, 15.5], [19.5, 15.5], [21.5, 19.5], [2.5, 19.5]], o(152)),
  ]],
  terminal: [24, 24, [
    g.rectangle(3, 4, 18, 16, o(161)),
    g.linearPath([[7, 9], [10, 12], [7, 15]], thin(162)),
    g.line(12, 15, 17, 15, thin(163)),
  ]],
  desktop: [24, 24, [
    g.rectangle(3, 4, 18, 12, o(171)),
    g.line(12, 16.5, 12, 19.5, thin(172)),
    g.line(8, 20, 16, 20, o(173)),
  ]],
  update: [24, 24, [
    g.arc(12, 12, 15, 15, Math.PI * 1.15, Math.PI * 2.85, false, o(181)),
    g.linearPath([[16.5, 3.5], [18.6, 6.4], [15.5, 7.8]], o(182)),
    g.linearPath([[12, 8.5], [12, 12.5], [14.5, 14]], thin(183)),
  ]],
  box: [24, 24, [g.rectangle(3.5, 3.5, 17, 17, o(191))]],
  'box-checked': [24, 24, [
    g.rectangle(3.5, 3.5, 17, 17, o(192)),
    g.linearPath([[6.5, 12], [10.5, 17], [21, 2.5]], o(193)),
  ]],
  star: [24, 24, [
    g.linearPath([[12, 2.5], [14.5, 9], [21.5, 9.5], [16, 14], [18, 21], [12, 17], [6, 21], [8, 14], [2.5, 9.5], [9.5, 9], [12, 2.5]], o(201, { roughness: 0.9 })),
  ]],

  // Doodles (non-square; stretched with preserveAspectRatio="none" where noted in the CSS).
  underline: [200, 14, [g.curve([[3, 9], [55, 5], [120, 10], [197, 6]], o(301, { roughness: 1.1, strokeWidth: 2.5 }))]],
  'arrow-left': [120, 60, [
    g.curve([[116, 8], [80, 10], [44, 44], [8, 44]], o(311, { roughness: 0.9 })),
    g.linearPath([[20, 34], [7, 44], [20, 54]], o(312)),
  ]],
  'arrow-down': [60, 90, [
    g.curve([[10, 4], [40, 18], [46, 52], [30, 84]], o(321, { roughness: 0.9 })),
    g.linearPath([[19, 74], [30, 86], [40, 73]], o(322)),
  ]],
  'arrow-both': [80, 24, [
    g.curve([[8, 12], [28, 5], [52, 19], [72, 12]], o(331, { roughness: 0.9 })),
    g.linearPath([[16, 5], [6, 12], [16, 19]], thin(332)),
    g.linearPath([[64, 5], [74, 12], [64, 19]], thin(333)),
  ]],
};

const fmt = (d) => d.replace(/(\d+\.\d{2})\d+/g, '$1');
let out = '<svg xmlns="http://www.w3.org/2000/svg">\n';
out += '<!-- Generated by site/tools/doodles.mjs (rough.js, fixed seeds). Do not edit by hand. -->\n';
for (const [name, [w, h, drawables]] of Object.entries(DOODLES)) {
  out += `<symbol id="${name}" viewBox="0 0 ${w} ${h}">`;
  for (const drawable of drawables) {
    for (const p of g.toPaths(drawable)) {
      const fill = p.fill && p.fill !== 'none' ? 'currentColor' : 'none';
      const stroke = p.stroke && p.stroke !== 'none' ? 'currentColor' : 'none';
      out += `<path d="${fmt(p.d)}" fill="${fill}" stroke="${stroke}" stroke-width="${p.strokeWidth}" stroke-linecap="round" stroke-linejoin="round" vector-effect="non-scaling-stroke"/>`;
    }
  }
  out += '</symbol>\n';
}
out += '</svg>\n';
const target = resolve(here, '../assets/doodles.svg');
writeFileSync(target, out);
console.log(`wrote ${target} (${Object.keys(DOODLES).length} doodles, ${(out.length / 1024).toFixed(1)} KiB)`);
