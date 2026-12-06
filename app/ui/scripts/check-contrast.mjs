#!/usr/bin/env node
// WCAG contrast check for every text/background pair the UI uses (DESIGN.md → Colors → Contrast), in every theme:
// paper from src/styles/tokens.generated.css, the others from their `[data-theme='…']` blocks in
// src/styles/themes.css (on top of paper, so a theme that leaves a role alone inherits it). Fails below 4.5:1 for
// text, below 3:1 for the non-text pairs (the focus outline and a textarea's frame, WCAG 1.4.11), and when `accent`
// (often the only sign of the selected item) is closer than ΔE 30 to a background it is drawn on.
// Run: node scripts/check-contrast.mjs [--verbose]   (part of `pnpm lint`)
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const read = (f) => fs.readFileSync(path.join(root, f), 'utf8');
const colorsIn = (css) => Object.fromEntries([...css.matchAll(/--wd-color-([\w-]+):\s*(#[0-9a-fA-F]{6})(?:[0-9a-fA-F]{2})?\s*;/g)].map((m) => [m[1], m[2]]));

const paper = colorsIn(read('src/styles/tokens.generated.css'));
const themes = { paper };
for (const m of read('src/styles/themes.css').matchAll(/\[data-theme='([\w-]+)'\]\s*\{([^}]*)\}/g)) {
  const own = colorsIn(m[2]);
  if (Object.keys(own).length) themes[m[1]] = { ...paper, ...own };
}

const HIGHLIGHTS = ['yellow', 'blue', 'green', 'pink', 'orange', 'pencil', 'red'];
/** Card washes by column role ("pencil" columns keep plain `surface` cards). */
const TINTS = ['yellow', 'blue', 'green', 'pink', 'orange', 'red'];
/** Drawing inks (DESIGN.md → Palette roles in drawings). */
const PENS = ['blue', 'green', 'red', 'orange'];
/** [text, background] pairs that occur in the UI. */
const PAIRS = [
  ['ink', 'canvas'], ['ink', 'surface'], ['ink', 'surface-sunken'],
  ['ink-muted', 'canvas'], ['ink-muted', 'surface'], ['ink-muted', 'surface-sunken'],
  ['on-ink', 'ink'],
  ['on-primary', 'primary'],
  // The accent swash ("this one") sits behind ink text: the selected nav item, tab or chip, a focused field.
  ['on-highlight', 'accent'], ['ink', 'accent'],
  ...HIGHLIGHTS.map((r) => ['on-highlight', `highlight-${r}`]),
  // Swashes also sit behind plain ink text: `.mark-under`, a focused field, prose headings and links.
  ...HIGHLIGHTS.map((r) => ['ink', `highlight-${r}`]),
  ['danger', 'canvas'], ['danger', 'surface'], ['danger', 'surface-sunken'],
  // A task card takes its column's wash: title in ink, source in ink-muted.
  ...TINTS.flatMap((r) => [['ink', `tint-${r}`], ['ink-muted', `tint-${r}`]]),
  // Drawings: strokes and text in a coloured ink, on the drawing's paper and on an exported/previewed surface.
  ...PENS.flatMap((r) => [[`pen-${r}`, 'canvas'], [`pen-${r}`, 'surface']]),
];
const MIN = 4.5;
/** Non-text pairs [foreground, background]: the focus outline is drawn in `primary` on the page and on panels; a
 *  textarea's only edge is its `field-line` frame, on a panel or on the page. */
const NON_TEXT = [
  ['primary', 'canvas'], ['primary', 'surface'], ['primary', 'surface-sunken'],
  ['field-line', 'canvas'], ['field-line', 'surface'],
];
const MIN_NON_TEXT = 3;
/** Fills that must stand apart from a background by colour, not only by luminance: the selected nav item, tab, tool
 *  or chip is often marked by `accent` alone, and hover paints `surface-sunken` (CIE76 ΔE; paper: 48–52). */
const DISTINCT = [['accent', 'canvas'], ['accent', 'surface'], ['accent', 'surface-sunken']];
const MIN_DELTA_E = 30;

const lum = (hex) => {
  const [r, g, b] = hex.slice(1).match(/../g).map((h) => parseInt(h, 16) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};
/** CIE L*a*b* (D65) of an sRGB hex colour. */
const lab = (hex) => {
  const [r, g, b] = hex.slice(1).match(/../g).map((h) => parseInt(h, 16) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  const f = (t) => (t > 216 / 24389 ? Math.cbrt(t) : ((24389 / 27) * t + 16) / 116);
  const [x, y, z] = [(0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047, 0.2126 * r + 0.7152 * g + 0.0722 * b, (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883].map(f);
  return [116 * y - 16, 500 * (x - y), 200 * (y - z)];
};
const deltaE = (a, b) => Math.hypot(...lab(a).map((v, i) => v - lab(b)[i]));

let failed = 0;
const rows = [];
for (const [name, colors] of Object.entries(themes)) {
  for (const [pairs, min] of [[PAIRS, MIN], [NON_TEXT, MIN_NON_TEXT]]) {
    for (const [fg, bg] of pairs) {
      if (!colors[fg] || !colors[bg]) {
        rows.push(`MISSING  ${name}: ${fg} on ${bg}`);
        failed++;
        continue;
      }
      const r = ratio(colors[fg], colors[bg]);
      if (r < min) failed++;
      rows.push(`${r < min ? 'FAIL' : 'ok  '}  ${r.toFixed(2).padStart(5)}  ${name}: ${fg} on ${bg}${min === MIN ? '' : ` (non-text, ≥ ${min})`}`);
    }
  }
  for (const [fg, bg] of DISTINCT) {
    if (!colors[fg] || !colors[bg]) {
      rows.push(`MISSING  ${name}: ${fg} on ${bg}`);
      failed++;
      continue;
    }
    const d = deltaE(colors[fg], colors[bg]);
    if (d < MIN_DELTA_E) failed++;
    rows.push(`${d < MIN_DELTA_E ? 'FAIL' : 'ok  '}  ΔE ${d.toFixed(1).padStart(4)}  ${name}: ${fg} against ${bg} (≥ ${MIN_DELTA_E})`);
  }
}
if (process.argv.includes('--verbose') || failed) console.log(rows.join('\n'));
if (failed) {
  console.error(`check-contrast: ${failed} pair(s) below their minimum (${MIN}:1 text, ${MIN_NON_TEXT}:1 non-text, ΔE ${MIN_DELTA_E} apart)`);
  process.exit(1);
}
const names = Object.keys(themes);
console.log(
  `check-contrast: ok (${PAIRS.length + NON_TEXT.length + DISTINCT.length} pairs × ${names.length} themes: ${names.join(', ')}; text ≥ ${MIN}:1, non-text ≥ ${MIN_NON_TEXT}:1, accent ΔE ≥ ${MIN_DELTA_E})`,
);
