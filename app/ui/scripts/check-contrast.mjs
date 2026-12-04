#!/usr/bin/env node
// WCAG contrast check for every text/background pair the UI uses (DESIGN.md → Colors → Contrast), in every theme:
// paper from src/styles/tokens.generated.css, the others from their `[data-theme='…']` blocks in
// src/styles/themes.css (on top of paper, so a theme that leaves a role alone inherits it). Fails below 4.5:1.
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

const lum = (hex) => {
  const [r, g, b] = hex.slice(1).match(/../g).map((h) => parseInt(h, 16) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};

let failed = 0;
const rows = [];
for (const [name, colors] of Object.entries(themes)) {
  for (const [fg, bg] of PAIRS) {
    if (!colors[fg] || !colors[bg]) {
      rows.push(`MISSING  ${name}: ${fg} on ${bg}`);
      failed++;
      continue;
    }
    const r = ratio(colors[fg], colors[bg]);
    if (r < MIN) failed++;
    rows.push(`${r < MIN ? 'FAIL' : 'ok  '}  ${r.toFixed(2).padStart(5)}  ${name}: ${fg} on ${bg}`);
  }
}
if (process.argv.includes('--verbose') || failed) console.log(rows.join('\n'));
if (failed) {
  console.error(`check-contrast: ${failed} pair(s) below ${MIN}:1`);
  process.exit(1);
}
const names = Object.keys(themes);
console.log(`check-contrast: ok (${PAIRS.length} pairs × ${names.length} themes: ${names.join(', ')}; all ≥ ${MIN}:1)`);
