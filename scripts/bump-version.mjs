#!/usr/bin/env node
// Sets the Workdesk version everywhere it is declared, then refreshes Cargo.lock.
//
//   node scripts/bump-version.mjs 0.2.0
//
// The app version (what the updater compares) comes from [workspace.package] in Cargo.toml: every crate inherits it
// (`version.workspace = true`) and tauri.conf.json has no version of its own, so Tauri reads the app crate's.
// The package.json versions are kept in step for consistency. Running it with the current version changes nothing.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const version = process.argv[2]?.replace(/^v/, '');
if (!version || !/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error('usage: node scripts/bump-version.mjs <major.minor.patch>');
  process.exit(1);
}

// Cargo.toml: the `version = "…"` line inside the [workspace.package] table.
const cargoFile = path.join(root, 'Cargo.toml');
const lines = fs.readFileSync(cargoFile, 'utf8').split('\n');
let inTable = false;
let previous;
for (let i = 0; i < lines.length; i++) {
  const header = lines[i].match(/^\s*\[([^\]]+)\]/);
  if (header) {
    if (inTable) break; // left [workspace.package] without finding a version
    inTable = header[1].trim() === 'workspace.package';
    continue;
  }
  const m = inTable && lines[i].match(/^(\s*version\s*=\s*")([^"]*)(".*)$/);
  if (m) {
    previous = m[2];
    lines[i] = `${m[1]}${version}${m[3]}`;
    break;
  }
}
if (previous === undefined) {
  console.error('could not find the [workspace.package] version in Cargo.toml');
  process.exit(1);
}
const changed = [];
if (previous !== version) {
  fs.writeFileSync(cargoFile, lines.join('\n'));
  changed.push('Cargo.toml');
}

// package.json files: replace the version text in place so the rest of the file keeps its formatting.
for (const rel of ['package.json', 'app/package.json', 'app/ui/package.json']) {
  const file = path.join(root, rel);
  if (!fs.existsSync(file)) {
    console.warn(`warning: ${rel} not found, skipped`);
    continue;
  }
  const text = fs.readFileSync(file, 'utf8');
  const pkg = JSON.parse(text);
  if (pkg.version === version) continue;
  let next = text.replace(/("version"\s*:\s*")[^"]*(")/, `$1${version}$2`);
  if (pkg.version === undefined || JSON.parse(next).version !== version) {
    next = `${JSON.stringify({ ...pkg, version }, null, 2)}\n`;
  }
  fs.writeFileSync(file, next);
  changed.push(rel);
}

// Cargo.lock: re-resolving updates the workspace crates' versions without touching dependencies.
const lockFile = path.join(root, 'Cargo.lock');
const lockBefore = fs.existsSync(lockFile) ? fs.readFileSync(lockFile, 'utf8') : '';
const metadata = (offline) =>
  execFileSync('cargo', ['metadata', '--format-version', '1', ...(offline ? ['--offline'] : [])], {
    cwd: root,
    stdio: ['ignore', 'ignore', 'pipe'],
  });
try {
  metadata(true);
} catch {
  // The offline resolve fails when the registry index isn't cached locally; allow cargo to fetch it.
  try {
    metadata(false);
  } catch (error) {
    console.error(`cargo metadata failed; refresh Cargo.lock by hand (cargo update --workspace):\n${error.stderr ?? error}`);
    process.exit(1);
  }
}
if (fs.existsSync(lockFile) && fs.readFileSync(lockFile, 'utf8') !== lockBefore) changed.push('Cargo.lock');

if (changed.length === 0) {
  console.log(`Workdesk is already at ${version}: nothing changed.`);
} else {
  console.log(`Workdesk ${previous} → ${version}: updated ${changed.join(', ')}.`);
  console.log(`Next: write docs/release-notes/v${version}.md, commit, then`);
  console.log(`  git tag v${version} && git push origin main v${version}`);
}
