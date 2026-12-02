#!/usr/bin/env node
// WCAG contrast check for every text/background pair the UI uses (DESIGN.md → Colors → Contrast).
// Reads the generated paper-theme values from src/styles/tokens.generated.css. Fails below 4.5:1.
// Run: node scripts/check-contrast.mjs   (part of `pnpm lint`)
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const css = fs.readFileSync(path.join(root, 'src/styles/tokens.generated.css'), 'utf8');
const colors = Object.fromEntries([...css.matchAll(/--wd-color-([\w-]+):\s*(#[0-9a-fA-F]{6})\s*;/g)].map((m) => [m[1], m[2]]));

/** [text, background] pairs that occur in the UI. */
const PAIRS = [
  ['ink', 'canvas'], ['ink', 'surface'], ['ink', 'surface-sunken'],
  ['ink-muted', 'canvas'], ['ink-muted', 'surface'], ['ink-muted', 'surface-sunken'],
  ['on-ink', 'ink'],
  ...['yellow', 'blue', 'green', 'pink', 'orange', 'pencil', 'red'].map((r) => ['on-highlight', `highlight-${r}`]),
  ['danger', 'canvas'], ['danger', 'surface'], ['danger', 'surface-sunken'],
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
for (const [fg, bg] of PAIRS) {
  if (!colors[fg] || !colors[bg]) {
    rows.push(`MISSING  ${fg} on ${bg}`);
    failed++;
    continue;
  }
  const r = ratio(colors[fg], colors[bg]);
  if (r < MIN) failed++;
  rows.push(`${r < MIN ? 'FAIL' : 'ok  '}  ${r.toFixed(2).padStart(5)}  ${fg} on ${bg}`);
}
if (process.argv.includes('--verbose') || failed) console.log(rows.join('\n'));
if (failed) {
  console.error(`check-contrast: ${failed} pair(s) below ${MIN}:1`);
  process.exit(1);
}
console.log(`check-contrast: ok (${PAIRS.length} pairs ≥ ${MIN}:1)`);
