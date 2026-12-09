#!/usr/bin/env node
// File-name lint: fails when two files in one folder of src/ have names that differ only in case once the
// extension is dropped (`read.ts` beside `Read.tsx`). Linux tells them apart, but Windows and macOS don't: there
// `import './Read'` finds read.ts first and the build breaks, which only CI's Windows job would show.
// Run: node scripts/check-names.mjs   (part of `pnpm lint`)
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const srcDir = path.join(root, 'src');

/** A file's name as a module specifier gives it: without its extensions (`View.test.tsx` → `View`). */
const stem = (name) => name.split('.')[0];

const clashes = [];
(function walk(dir) {
  const entries = fs.readdirSync(dir, { withFileTypes: true });
  const byKey = new Map();
  for (const entry of entries) {
    if (entry.isDirectory()) {
      walk(path.join(dir, entry.name));
      continue;
    }
    const key = stem(entry.name).toLowerCase();
    byKey.set(key, [...(byKey.get(key) ?? []), entry.name]);
  }
  // Folders take part too: `./Read` would also find a `read/` folder's index.
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const key = entry.name.toLowerCase();
    if (byKey.has(key)) byKey.set(key, [...byKey.get(key), `${entry.name}/`]);
  }
  for (const names of byKey.values()) {
    if (new Set(names.map((n) => stem(n.replace(/\/$/, '')))).size > 1) {
      clashes.push(`${path.relative(root, dir)}: ${names.join(', ')}`);
    }
  }
})(srcDir);

if (clashes.length > 0) {
  console.error('check-names: names that differ only in case (Windows and macOS see one file):');
  for (const clash of clashes) console.error(`  ${clash}`);
  process.exit(1);
}
console.log('check-names: ok');
