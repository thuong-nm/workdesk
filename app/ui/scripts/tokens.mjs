#!/usr/bin/env node
// Regenerates the design tokens from /DESIGN.md (front matter) with the design-md-library skill's tokens.py.
//
//   DESIGN_MD_SKILL=/path/to/design-md-library pnpm --dir app/ui tokens
//
// Writes (both checked in, because the skill is not part of this repo):
//   src/styles/tokens.generated.css  — `:root, [data-theme='paper'] { --wd-color-*, --wd-radius-*, --wd-space-* }`
//                                       (paper theme values; the attribute selector lets an element inside the night
//                                       theme switch back to paper, e.g. the theme previews) + `.wd-text-*` classes
//   src/styles/tokens.generated.cjs  — Tailwind `theme.extend` object; tailwind.config.ts maps every colour to
//                                       `var(--wd-color-*)`, so themes only swap CSS variable values.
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

const css = run('--format', 'css', '--prefix', 'wd');
if (!css.includes(':root {')) throw new Error('tokens.py: expected a `:root {` block');
fs.writeFileSync(
  path.join(ui, 'src/styles/tokens.generated.css'),
  `/*${header('').trimEnd()} */\n${css.replace(':root {', ":root,\n[data-theme='paper'] {")}\n`,
);
fs.writeFileSync(path.join(ui, 'src/styles/tokens.generated.cjs'), `${header('//')}${run('--format', 'tailwind')}\n`);
console.log('tokens: wrote src/styles/tokens.generated.css and src/styles/tokens.generated.cjs');
