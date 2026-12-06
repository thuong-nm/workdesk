#!/usr/bin/env node
// Design-system lint (DESIGN.md → Do's and Don'ts). Fails on, in src/ (tests excluded):
//  - raw colours (hex / rgb() / hsl() literals) outside the token/theme files
//  - Tailwind border widths the theme doesn't have (`border-2` …), which Tailwind drops without a word
//  - Tailwind arbitrary values (`bg-[#…]`, `p-[13px]`, `rounded-[…]` …) — use tokens or a CSS class
//  - Tailwind default palette / radius / size / weight names (the theme only contains DESIGN.md tokens)
//  - gradients (except the board's dot grid, marked `design-lint-allow: dot-grid`), blur, blurred shadows
//  - px border-radius in CSS (use var(--wd-radius-*))
//  - emoji (icons are hand-drawn rough.js strokes)
// Then runs the contrast check (scripts/check-contrast.mjs).
// Run: node scripts/check-design.mjs   (part of `pnpm lint`)
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..');
const srcDir = path.join(root, 'src');

const TOKEN_FILES = new Set([
  path.join('src', 'styles', 'tokens.generated.css'),
  path.join('src', 'styles', 'tokens.generated.cjs'),
  path.join('src', 'styles', 'themes.css'),
]);

const B = '(?<![\\w\\-/:])'; // class-name start (allow variant prefixes like hover:)
const E = '(?![\\w\\-])';
const PALETTE = 'white|black|gray|grey|slate|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose';
const RULES = [
  { id: 'raw-hex', re: /(?<![\w&])#(?:[0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})(?![\w-])/g, msg: 'raw hex colour — use a token' },
  { id: 'raw-color-fn', re: /\b(?:rgba?|hsla?|oklch|lab|lch)\((?!\s*var\()/g, msg: 'raw colour function — use a token' },
  { id: 'arbitrary-value', re: /(?<![\w-])(?:[a-z-]+:)*-?[a-z][a-z0-9-]*-\[[^\]\s]+\]/g, msg: 'Tailwind arbitrary value — use a token or a CSS class' },
  {
    id: 'default-palette',
    re: new RegExp(`${B}(?:bg|text|border|ring|outline|fill|stroke|divide|decoration|accent|caret|placeholder|from|via|to)-(?:${PALETTE})(?:-\\d{2,3})?${E}`, 'g'),
    msg: 'Tailwind default palette — use DESIGN.md colour roles',
  },
  { id: 'radius', re: new RegExp(`${B}rounded(?:-[trblse]{1,2})?(?:-(?:xs|sm|md|lg|xl|2xl|3xl|full))?${E}(?!-)`, 'g'), msg: 'radius — use rounded-sketch-1..4 | swash | blob | none' },
  { id: 'radius-css', re: /border-radius:\s*\d/g, msg: 'px border-radius in CSS — use var(--wd-radius-*)' },
  // The theme has only `border` (2px), `border-thin` (1.5px) and `border-0`; Tailwind silently drops `border-2` etc.
  { id: 'border-width', re: new RegExp(`${B}border(?:-[trblxyse])?-(?:[1-9]\\d*|px)${E}`, 'g'), msg: 'border width — use border | border-thin | border-0' },
  { id: 'text-size', re: new RegExp(`${B}text-(?:xs|sm|base|lg|xl|[2-9]xl)${E}`, 'g'), msg: 'Tailwind text size — use a wd-text-* style' },
  { id: 'weight', re: new RegExp(`${B}font-(?:thin|extralight|light|medium|bold|extrabold|black)${E}`, 'g'), msg: 'font weight — only 400 / 600' },
  { id: 'weight-css', re: /font-weight:\s*(?:[1-357-9]00|bold|bolder|lighter)\b/g, msg: 'font weight — only 400 / 600' },
  { id: 'shadow', re: new RegExp(`${B}shadow(?:-(?:sm|md|lg|xl|2xl|inner))?${E}(?!-)`, 'g'), msg: 'shadow — only shadow-sketch | sketch-lift | sketch-press | none' },
  { id: 'blur', re: /(?<![\w.-])(?:backdrop-blur|blur-(?:none|sm|md|lg|xl|2xl|3xl)|drop-shadow)(?![\w-])|filter:\s*blur|feDisplacementMap|feTurbulence/g, msg: 'no blur / drop shadows / displacement filters' },
  { id: 'gradient', re: /\bbg-gradient-to-|\b(?:linear|radial|conic)-gradient\(/g, msg: 'no gradients (dot grid is the only exception)' },
  { id: 'emoji', re: /\p{Extended_Pictographic}/gu, msg: 'no emoji — use a hand-drawn icon' },
];

function walk(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) {
      if (e.name !== 'test') walk(p, out);
    } else if (/\.(tsx?|css|cjs)$/.test(e.name) && !/\.test\.tsx?$/.test(e.name)) out.push(p);
  }
  return out;
}

const problems = [];
for (const file of walk(srcDir)) {
  const rel = path.relative(root, file);
  if (TOKEN_FILES.has(rel)) continue;
  const lines = fs.readFileSync(file, 'utf8').split('\n');
  let inBlock = false;
  lines.forEach((raw, i) => {
    const allow = /design-lint-allow:\s*([\w-]+)/.exec(raw)?.[1];
    let line = raw;
    if (inBlock) {
      const end = line.indexOf('*/');
      if (end < 0) return;
      line = line.slice(end + 2);
      inBlock = false;
    }
    line = line.replace(/\/\*.*?\*\//g, '');
    const open = line.indexOf('/*');
    if (open >= 0) {
      line = line.slice(0, open);
      inBlock = true;
    }
    line = line.replace(/(^|[^:\w])\/\/.*$/, '$1');
    for (const r of RULES) {
      if (allow === 'dot-grid' && r.id === 'gradient') continue;
      r.re.lastIndex = 0;
      let m;
      while ((m = r.re.exec(line))) problems.push(`${rel}:${i + 1}:${m.index + 1}  ${r.id}  ${r.msg}  →  ${m[0]}`);
    }
  });
}

if (problems.length) {
  console.error(problems.join('\n'));
  console.error(`\ncheck-design: ${problems.length} problem(s). See DESIGN.md (Do's and Don'ts).`);
  process.exit(1);
}
console.log('check-design: ok');
execFileSync(process.execPath, [path.join(here, 'check-contrast.mjs')], { stdio: 'inherit' });
