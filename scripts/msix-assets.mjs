#!/usr/bin/env node
// Renders the Microsoft Store package images (packaging/msix/Assets/) and the Store listing logos
// (packaging/msix/listing/: 1:1 at 300, 150 and 71 pixels) from app-icon.svg, with the Tauri CLI's own SVG renderer (`tauri icon --png`).
// Run from the repository root after changing the icon:
//
//   node scripts/msix-assets.mjs
//
// Every logo comes at the scales 100/125/150/200/400 (resources.pri picks one per display); the 44×44 logo also
// comes at the target sizes the taskbar and Start ask for, plain and "unplated" (the tile carries its own
// background, so the unplated images are the same pictures). Wide310x150 is the 150×150 picture centred on a
// transparent canvas. See DECISIONS D84 and packaging/msix/AppxManifest.xml.

import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateSync, inflateSync } from 'node:zlib';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const assets = join(root, 'packaging', 'msix', 'Assets');
const listing = join(root, 'packaging', 'msix', 'listing');
const tauri = join(root, 'app', 'node_modules', '@tauri-apps', 'cli', 'tauri.js');

const SCALES = [100, 125, 150, 200, 400];
const LOGOS = { StoreLogo: 50, Square44x44Logo: 44, Square71x71Logo: 71, Square150x150Logo: 150, Square310x310Logo: 310 };
const TARGET_SIZES = [16, 24, 32, 48, 256];
const WIDE = { name: 'Wide310x150Logo', width: 310, height: 150 };
const LISTING_TILES = [300, 150, 71];

const px = (base, scale) => Math.round((base * scale) / 100);

// Every square size to render.
const sizes = new Set([...TARGET_SIZES, ...LISTING_TILES]);
for (const base of Object.values(LOGOS)) for (const s of SCALES) sizes.add(px(base, s));
for (const s of SCALES) sizes.add(px(WIDE.height, s));

const work = mkdtempSync(join(tmpdir(), 'workdesk-msix-assets-'));
try {
  try {
    execFileSync(process.execPath, [tauri, 'icon', join(root, 'app-icon.svg'), '--png', [...sizes].join(','), '-o', work], {
      stdio: ['ignore', 'ignore', 'pipe'],
    });
  } catch (e) {
    throw new Error(`tauri icon failed (run pnpm install first):\n${e.stderr ?? e.message}`);
  }
  const square = (size) => readFileSync(join(work, `${size}x${size}.png`));

  rmSync(assets, { recursive: true, force: true });
  mkdirSync(assets, { recursive: true });

  for (const [name, base] of Object.entries(LOGOS)) {
    for (const s of SCALES) writeFileSync(join(assets, `${name}.scale-${s}.png`), square(px(base, s)));
  }
  for (const size of TARGET_SIZES) {
    for (const suffix of ['', '_altform-unplated', '_altform-lightunplated']) {
      writeFileSync(join(assets, `Square44x44Logo.targetsize-${size}${suffix}.png`), square(size));
    }
  }
  for (const s of SCALES) {
    const width = px(WIDE.width, s);
    const height = px(WIDE.height, s);
    writeFileSync(join(assets, `${WIDE.name}.scale-${s}.png`), centred(decodePng(square(height)), width, height));
  }
  rmSync(listing, { recursive: true, force: true });
  mkdirSync(listing, { recursive: true });
  for (const size of LISTING_TILES) writeFileSync(join(listing, `app-tile-${size}.png`), square(size));

  console.log(`${readdirSync(assets).length} images in ${assets}, ${readdirSync(listing).length} Store logos in ${listing}`);
} finally {
  rmSync(work, { recursive: true, force: true });
}

/** `image` centred on a transparent `width` × `height` canvas, as a PNG. */
function centred(image, width, height) {
  const out = Buffer.alloc(width * height * 4);
  const left = Math.floor((width - image.width) / 2);
  const top = Math.floor((height - image.height) / 2);
  for (let y = 0; y < image.height; y++) {
    image.rgba.copy(out, ((top + y) * width + left) * 4, y * image.width * 4, (y + 1) * image.width * 4);
  }
  return encodePng({ width, height, rgba: out });
}

/** Decodes the 8-bit RGBA, non-interlaced PNGs the Tauri CLI writes (anything else is refused). */
function decodePng(png) {
  let width = 0;
  let height = 0;
  const idat = [];
  for (let at = 8; at < png.length; ) {
    const length = png.readUInt32BE(at);
    const type = png.toString('latin1', at + 4, at + 8);
    const data = png.subarray(at + 8, at + 8 + length);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      if (data[8] !== 8 || data[9] !== 6 || data[12] !== 0) throw new Error('Expected an 8-bit RGBA, non-interlaced PNG.');
    } else if (type === 'IDAT') {
      idat.push(data);
    }
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * 4;
  const rgba = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    const line = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= 4 ? rgba[y * stride + x - 4] : 0;
      const b = y > 0 ? rgba[(y - 1) * stride + x] : 0;
      const c = x >= 4 && y > 0 ? rgba[(y - 1) * stride + x - 4] : 0;
      let predictor;
      if (filter === 0) predictor = 0;
      else if (filter === 1) predictor = a;
      else if (filter === 2) predictor = b;
      else if (filter === 3) predictor = (a + b) >> 1;
      else if (filter === 4) predictor = paeth(a, b, c);
      else throw new Error(`Unknown PNG filter ${filter}.`);
      rgba[y * stride + x] = (line[x] + predictor) & 0xff;
    }
  }
  return { width, height, rgba };
}

function paeth(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  return pb <= pc ? b : c;
}

/** An 8-bit RGBA PNG (filter 0 on every line). */
function encodePng({ width, height, rgba }) {
  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 6, 0, 0, 0], 8);
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([signature, chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw, { level: 9 })), chunk('IEND', Buffer.alloc(0))]);
}

function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, 'latin1');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, crc]);
}

function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let k = 0; k < 8; k++) crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
  }
  return (crc ^ 0xffffffff) >>> 0;
}
