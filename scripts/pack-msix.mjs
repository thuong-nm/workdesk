#!/usr/bin/env node
// Builds the Microsoft Store package (MSIX) from a release build of workdesk.exe (RELEASING.md → Microsoft Store).
//
//   cd app && pnpm tauri build --no-bundle && cd ..
//   node scripts/pack-msix.mjs --exe target/release/workdesk.exe [--out dist/msix] [--layout-only]
//
// 1. Version: [workspace.package] in Cargo.toml becomes "major.minor.patch.0". The Store reserves the fourth part
//    and rejects a first part of 0; a pre-release has no MSIX form.
// 2. Layout (<out>/layout): workdesk.exe, app/msix/AppxManifest.xml with the version filled in, and the logos
//    rendered from app-icon.svg at every scale and target size Windows asks for.
// 3. Windows only: resources.pri (makepri) and the unsigned package <out>/Workdesk-<version>-x64.msix (makeappx).
//    The Store signs it. --layout-only stops after step 2, on any OS.
//
// The Windows SDK tools come from WINDOWS_SDK_BIN when set, else the newest "Windows Kits\10\bin\<version>\x64".
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const USAGE = 'usage: node scripts/pack-msix.mjs --exe <workdesk.exe> [--out <dir>] [--layout-only]';

function fail(message) {
  console.error(`pack-msix: ${message}`);
  process.exit(1);
}

// --- Arguments ---
const opts = { exe: undefined, out: path.join(root, 'dist', 'msix'), layoutOnly: false };
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i++) {
  const a = argv[i];
  if (a === '--exe' && argv[i + 1]) opts.exe = argv[++i];
  else if (a === '--out' && argv[i + 1]) opts.out = argv[++i];
  else if (a === '--layout-only') opts.layoutOnly = true;
  else fail(`unexpected argument "${a}"\n${USAGE}`);
}
if (!opts.exe) fail(USAGE);
const exe = path.resolve(opts.exe);
if (!fs.statSync(exe, { throwIfNoEntry: false })?.isFile()) {
  fail(`${exe} does not exist. Build it first: cd app && pnpm tauri build --no-bundle`);
}
if (!opts.layoutOnly && process.platform !== 'win32') {
  fail('makepri and makeappx only run on Windows. Pass --layout-only to stop after the layout.');
}
const out = path.resolve(opts.out);

// --- 1. Version ---
const cargo = fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8');
const table = cargo.match(/^\[workspace\.package\][^\n]*\n([\s\S]*?)(?=^\[|(?![\s\S]))/m)?.[1] ?? '';
const version = table.match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) fail('no version in the [workspace.package] table of Cargo.toml');
const parts = version.match(/^(\d+)\.(\d+)\.(\d+)$/)?.slice(1).map(Number);
if (!parts) fail(`version ${version}: the Store takes major.minor.patch only (no pre-release).`);
if (parts[0] === 0) fail(`version ${version}: the Store needs a major version above 0.`);
if (parts.some((p) => p > 65535)) fail(`version ${version}: each part must be at most 65535.`);
const packageVersion = `${parts.join('.')}.0`;

// --- 2. Layout ---
const template = fs.readFileSync(path.join(root, 'app', 'msix', 'AppxManifest.xml'), 'utf8');
if (!template.includes('{{VERSION}}')) fail('app/msix/AppxManifest.xml has no {{VERSION}} placeholder.');
// makepri only says "Appx manifest not found or is invalid" for a malformed manifest; this is the easy mistake.
for (const [, comment] of template.matchAll(/<!--([\s\S]*?)-->/g)) {
  if (comment.includes('--')) fail('app/msix/AppxManifest.xml: an XML comment cannot contain "--".');
}
const manifest = template.replaceAll('{{VERSION}}', packageVersion);
if (manifest.includes('Publisher="CN=Workdesk Development"')) {
  const msg =
    'app/msix/AppxManifest.xml still has the development identity: the package installs for testing only and ' +
    'the Store rejects it (RELEASING.md → Microsoft Store).';
  console.warn(process.env.GITHUB_ACTIONS ? `::warning::${msg}` : `warning: ${msg}`);
}

const layout = path.join(out, 'layout');
fs.rmSync(layout, { recursive: true, force: true });
fs.mkdirSync(path.join(layout, 'Assets'), { recursive: true });
fs.copyFileSync(exe, path.join(layout, 'workdesk.exe'));
fs.writeFileSync(path.join(layout, 'AppxManifest.xml'), manifest);

// The manifest names Assets\<logo>.png; resources.pri maps that to the file with the right qualifier.
const logos = [];
for (const [name, base] of [
  ['Square44x44Logo', 44], // taskbar, Start menu, title bar
  ['Square150x150Logo', 150], // Start tile (Windows 10)
  ['StoreLogo', 50], // installer and Store
]) {
  for (const scale of [100, 125, 150, 200, 400]) {
    logos.push({ file: `${name}.scale-${scale}.png`, size: Math.round((base * scale) / 100) });
  }
}
// Exact sizes for the taskbar and Start menu. "unplated": Windows 10 draws no accent-coloured plate behind them
// (the icon has its own tile), "lightunplated": the same for the light taskbar.
for (const size of [16, 24, 32, 48, 256]) {
  for (const alt of ['', '_altform-unplated', '_altform-lightunplated']) {
    logos.push({ file: `Square44x44Logo.targetsize-${size}${alt}.png`, size });
  }
}

// `tauri icon` renders app-icon.svg (the source of every app icon, DESIGN.md → App icon) at the given sizes.
const sizes = [...new Set(logos.map((l) => l.size))].sort((a, b) => a - b);
const rendered = fs.mkdtempSync(path.join(os.tmpdir(), 'workdesk-msix-'));
try {
  const cli = path.join(root, 'app', 'node_modules', '@tauri-apps', 'cli');
  const bin = JSON.parse(fs.readFileSync(path.join(cli, 'package.json'), 'utf8')).bin;
  const script = path.join(cli, typeof bin === 'string' ? bin : bin.tauri);
  const svg = path.join(root, 'app-icon.svg');
  const sizeArgs = sizes.flatMap((s) => ['--png', String(s)]);
  try {
    // Quiet unless it fails: the CLI logs a line per file.
    execFileSync(process.execPath, [script, 'icon', svg, '--output', rendered, ...sizeArgs], {
      cwd: path.join(root, 'app'),
      stdio: ['ignore', 'pipe', 'pipe'],
    });
  } catch (e) {
    fail(`tauri icon failed:\n${e.stdout ?? ''}${e.stderr ?? ''}`);
  }
  for (const { file, size } of logos) {
    fs.copyFileSync(path.join(rendered, `${size}x${size}.png`), path.join(layout, 'Assets', file));
  }
} finally {
  fs.rmSync(rendered, { recursive: true, force: true });
}
console.log(`Layout for ${packageVersion}: ${layout} (${logos.length} logos)`);
if (opts.layoutOnly) process.exit(0);

// --- 3. resources.pri and the package (Windows) ---
function compareVersions(a, b) {
  const x = a.split('.').map(Number);
  const y = b.split('.').map(Number);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
  }
  return 0;
}

function sdkTool(name) {
  const dirs = [];
  if (process.env.WINDOWS_SDK_BIN) dirs.push(process.env.WINDOWS_SDK_BIN);
  const kits = path.join(process.env['ProgramFiles(x86)'] ?? 'C:\\Program Files (x86)', 'Windows Kits', '10', 'bin');
  if (fs.existsSync(kits)) {
    const versions = fs.readdirSync(kits).filter((d) => /^10\.\d+\.\d+\.\d+$/.test(d));
    versions.sort(compareVersions).reverse();
    dirs.push(...versions.map((v) => path.join(kits, v, 'x64')));
  }
  for (const dir of dirs) {
    const tool = path.join(dir, `${name}.exe`);
    if (fs.existsSync(tool)) return tool;
  }
  return fail(`${name}.exe not found: install the Windows SDK, or set WINDOWS_SDK_BIN to the folder that holds it.`);
}

// Quiet unless a tool fails; makepri writes UTF-16.
function run(tool, args) {
  try {
    execFileSync(tool, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  } catch (e) {
    const text = (b) => (b?.includes(0) ? b.toString('utf16le') : (b?.toString() ?? ''));
    fail(`${path.basename(tool)} ${args[0]} failed:\n${text(e.stdout)}${text(e.stderr)}`);
  }
}
const makepri = sdkTool('makepri');
const makeappx = sdkTool('makeappx');
const priconfig = path.join(out, 'priconfig.xml');
run(makepri, ['createconfig', '/cf', priconfig, '/dq', 'en-US', '/pv', '10.0.0', '/o']);
run(makepri, [
  'new',
  '/pr', layout,
  '/cf', priconfig,
  '/mn', path.join(layout, 'AppxManifest.xml'),
  '/of', path.join(layout, 'resources.pri'),
  '/o',
]);
const msix = path.join(out, `Workdesk-${version}-x64.msix`);
run(makeappx, ['pack', '/d', layout, '/p', msix, '/o']);

console.log(`Package: ${msix}`);
if (process.env.GITHUB_OUTPUT) {
  fs.appendFileSync(process.env.GITHUB_OUTPUT, `msix=${msix}\nversion=${version}\n`);
}
