#!/usr/bin/env node
// Regenerates the design tokens from /DESIGN.md (front matter) with the design-md-library skill's tokens.py.
//
//   DESIGN_MD_SKILL=/path/to/design-md-library pnpm --dir app/ui tokens
//
// Writes (both checked in, because the skill is not part of this repo):
//   src/styles/tokens.generated.css  — `:root, [data-theme] { --wd-color-*, --wd-radius-*, --wd-space-*, --wd-font-* }`
//                                       (paper values; every element that names a theme starts from them, so a theme
//                                       block in themes.css only overrides what differs, also when it is nested inside
//                                       another theme, e.g. the theme previews) + `.wd-text-*` classes
//   src/styles/tokens.generated.cjs  — Tailwind `theme.extend` object; tailwind.config.ts maps every colour to
//                                       `var(--wd-color-*)`, so themes only swap CSS variable values.
//
// Typography is themeable too (DESIGN.md → Themes): each `.wd-text-*` class takes its family from a role variable
// (`--wd-font-hand` / `-body` / `-mono`, paper's stacks from DESIGN.md), the handwriting role's sizes are multiplied
// by `--wd-font-hand-scale` (a theme with a plain face there sets it below 1) and the title styles take their weight
// from `--wd-font-title-weight`. Both have their paper values in src/styles/themes.css.
// Needs python3 with PyYAML. Run `pnpm --dir app/ui lint` afterwards (contrast + design rules).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ui = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const designMd = path.resolve(ui, '../../DESIGN.md');
const skill = process.env.DESIGN_MD_SKILL;
if (!skill) {
  console.error('Set DESIGN_MD_SKILL to the design-md-library skill directory (the one containing scripts/tokens.py).');
  process.exit(1);
}
const script = path.join(skill, 'scripts', 'tokens.py');
const run = (...args) => execFileSync('python3', [script, designMd, ...args], { encoding: 'utf8' });
const header = (c) => `${c} GENERATED from DESIGN.md by scripts/tokens.mjs (design-md-library tokens.py) — do not edit by hand.\n`;

/** The first family of a stack names its role variable. */
const FAMILY_ROLES = { 'Patrick Hand': 'hand', Nunito: 'body', 'JetBrains Mono': 'mono' };
/** Styles whose weight a theme may change (Indigo sets its titles in a light weight, Whiteboard in a medium one). */
const TITLES = new Set(['module-title', 'section-title', 'column-title', 'prose-h1', 'prose-h2', 'prose-h3']);

const css = run('--format', 'css', '--prefix', 'wd');
const rootEnd = css.indexOf('\n}\n');
if (!css.startsWith(':root {') || rootEnd < 0) throw new Error('tokens.py: expected a leading `:root { … }` block');

const stacks = {};
const classes = css
  .slice(rootEnd + 3)
  .split('\n')
  .filter(Boolean)
  .map((rule) => {
    const m = /^\.wd-text-([\w-]+) \{ font-family: (.+?); font-size: (\S+); font-weight: (\d+);(.*)\}$/.exec(rule);
    if (!m) throw new Error(`tokens.py: unexpected typography rule: ${rule}`);
    const [, name, stack, size, weight, rest] = m;
    const family = /^'?([^',]+)/.exec(stack)[1];
    const role = FAMILY_ROLES[family];
    if (!role) throw new Error(`.wd-text-${name}: no role variable for the family ${family} (FAMILY_ROLES)`);
    if (stacks[role] && stacks[role] !== stack) throw new Error(`.wd-text-${name}: the ${role} role has two different stacks`);
    stacks[role] = stack;
    const fontSize = role === 'hand' ? `calc(${size} * var(--wd-font-hand-scale))` : size;
    const fontWeight = TITLES.has(name) ? 'var(--wd-font-title-weight)' : weight;
    return `.wd-text-${name} { font-family: var(--wd-font-${role}); font-size: ${fontSize}; font-weight: ${fontWeight};${rest}}`;
  });
const fonts = Object.entries(stacks).map(([role, stack]) => `  --wd-font-${role}: ${stack};`);

fs.writeFileSync(
  path.join(ui, 'src/styles/tokens.generated.css'),
  `/*${header('').trimEnd()} */\n:root,\n[data-theme] {${css.slice(':root {'.length, rootEnd)}\n${fonts.join('\n')}\n}\n${classes.join('\n')}\n`,
);
fs.writeFileSync(path.join(ui, 'src/styles/tokens.generated.cjs'), `${header('//')}${run('--format', 'tailwind')}\n`);
console.log('tokens: wrote src/styles/tokens.generated.css and src/styles/tokens.generated.cjs');
