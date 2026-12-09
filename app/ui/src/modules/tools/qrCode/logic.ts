// Making a QR code: the `qrcode` library picks the version, the segments (numeric, alphanumeric or byte; text goes as
// UTF-8) and the mask, and this file draws its module matrix itself: one SVG path (a rectangle per run of dark modules
// in a row, not one element per module), and RGBA pixels for the PNG, which tests also hand to jsQR to read back.
import { create } from 'qrcode';

export type Level = 'L' | 'M' | 'Q' | 'H';
export const LEVELS: readonly Level[] = ['L', 'M', 'Q', 'H'];

/** About how much of a code each error correction level still reads when damaged or covered (ISO/IEC 18004), in %. */
export const RECOVERY: Record<Level, number> = { L: 7, M: 15, Q: 25, H: 30 };

/** The PNG's size in pixels and the light margin around the code in modules: what the options allow. */
export const SIZE = { min: 128, max: 4096, default: 512 } as const;
export const MARGIN = { min: 0, max: 16, default: 4 } as const;
/** The margin the standard asks for; less works with many scanners, but not all. */
export const STANDARD_MARGIN = 4;

/** The modes a whole text can be written in, for the capacity it has. */
export type TextMode = 'numeric' | 'alphanumeric' | 'byte';
export type SegmentMode = TextMode | 'kanji';

/** The most a code holds (version 40) at each level, in digits, characters or bytes (ISO/IEC 18004, table 7). */
export const MAX_CAPACITY: Record<TextMode, Record<Level, number>> = {
  numeric: { L: 7089, M: 5596, Q: 3993, H: 3057 },
  alphanumeric: { L: 4296, M: 3391, Q: 2420, H: 1852 },
  byte: { L: 2953, M: 2331, Q: 1663, H: 1273 },
};

/** A code's modules, row by row: `modules[row * size + col]` is 1 for a dark module. */
export interface Matrix {
  size: number;
  modules: Uint8Array;
}

/** A run of the text in one mode; `length` counts digits, characters or bytes, as the mode does. */
export interface Segment {
  mode: SegmentMode;
  length: number;
}

export interface MadeQr {
  matrix: Matrix;
  /** 1–40: the code is 17 + 4 × version modules on a side. */
  version: number;
  level: Level;
  segments: Segment[];
}

/**
 * The text doesn't fit at `level`. `length` and `limit` count in `mode`'s unit (UTF-8 bytes for byte mode). `fitsAt`
 * is the most protective lower level it fits at, if any.
 */
export interface TooLong {
  code: 'tooLong';
  mode: TextMode;
  length: number;
  limit: number;
  level: Level;
  fitsAt: Level | null;
}

export type MakeResult = { ok: true; qr: MadeQr } | { ok: false; error: TooLong };

const SEGMENT_MODES: Record<string, SegmentMode> = { Numeric: 'numeric', Alphanumeric: 'alphanumeric', Byte: 'byte', Kanji: 'kanji' };

/** The one mode the whole text can be written in: what its capacity is counted in. */
export function textMode(text: string): TextMode {
  if (/^[0-9]*$/.test(text)) return 'numeric';
  if (/^[0-9A-Z $%*+\-./:]*$/.test(text)) return 'alphanumeric';
  return 'byte';
}

/** The text's length in `mode`'s unit: digits or characters, or its UTF-8 bytes. */
export const textLength = (text: string, mode: TextMode): number => (mode === 'byte' ? new TextEncoder().encode(text).length : text.length);

/** The library throws this (and only this, for a non-empty string) when no version holds the text. */
const isTooBig = (e: unknown) => e instanceof Error && /too big|cannot contain/i.test(e.message);

function tryCreate(text: string, level: Level): MadeQr | null {
  try {
    const qr = create(text, { errorCorrectionLevel: level });
    return {
      matrix: { size: qr.modules.size, modules: Uint8Array.from(qr.modules.data) },
      version: qr.version,
      level,
      segments: qr.segments.map((s) => ({ mode: SEGMENT_MODES[s.mode.id] ?? 'byte', length: s.getLength() })),
    };
  } catch (e) {
    if (isTooBig(e)) return null;
    throw e;
  }
}

/** The QR code of `text` (not empty) at `level`, or why it doesn't fit. */
export function makeQr(text: string, level: Level): MakeResult {
  const qr = tryCreate(text, level);
  if (qr) return { ok: true, qr };
  const mode = textMode(text);
  // The lower levels, most protective first: the first that holds the text is the one to suggest. The library's
  // own mixed segments may hold more than `mode` alone, so it decides, not the table.
  const lower = LEVELS.slice(0, LEVELS.indexOf(level)).reverse();
  const fitsAt = lower.find((l) => tryCreate(text, l) !== null) ?? null;
  return { ok: false, error: { code: 'tooLong', mode, length: textLength(text, mode), limit: MAX_CAPACITY[mode][level], level, fitsAt } };
}

const isDark = (m: Matrix, row: number, col: number) => m.modules[row * m.size + col] === 1;

/** Modules on a side with the margin on both sides. */
export const sideModules = (matrix: Matrix, margin: number) => matrix.size + 2 * margin;

/** The dark modules as one path in module units, shifted by `margin`: a rectangle per run of dark modules in a row. */
export function qrPath(matrix: Matrix, margin: number): string {
  const parts: string[] = [];
  for (let row = 0; row < matrix.size; row++) {
    let col = 0;
    while (col < matrix.size) {
      if (!isDark(matrix, row, col)) {
        col++;
        continue;
      }
      const start = col;
      while (col < matrix.size && isDark(matrix, row, col)) col++;
      const run = col - start;
      parts.push(`M${start + margin} ${row + margin}h${run}v1h-${run}z`);
    }
  }
  return parts.join('');
}

/**
 * The code as an SVG file: black modules on a white square (scanners need dark on light, whatever the app's theme),
 * `px` pixels wide by default, with crisp edges so no viewer blurs the modules.
 */
export function qrSvg(matrix: Matrix, margin: number, px: number): string {
  const n = sideModules(matrix, margin);
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${px}" height="${px}" viewBox="0 0 ${n} ${n}" shape-rendering="crispEdges">` +
    `<rect width="${n}" height="${n}" fill="white"/><path fill="black" d="${qrPath(matrix, margin)}"/></svg>\n`
  );
}

/** The PNG's side: the size asked for, or more when that would leave a module less than a pixel. */
export const pngSide = (matrix: Matrix, margin: number, px: number) => Math.max(px, sideModules(matrix, margin));

/**
 * The code as RGBA pixels, `side` × `side`, black on white and opaque. Each pixel takes the module under its left or
 * top edge (nearest neighbour), so the image is exactly `side` wide and sharp; modules differ by a pixel at most.
 */
export function qrPixels(matrix: Matrix, margin: number, side: number): Uint8ClampedArray<ArrayBuffer> {
  const n = sideModules(matrix, margin);
  const moduleAt = new Int32Array(side);
  for (let i = 0; i < side; i++) moduleAt[i] = Math.floor((i * n) / side) - margin;
  const out = new Uint8ClampedArray(side * side * 4);
  for (let y = 0; y < side; y++) {
    const row = moduleAt[y];
    for (let x = 0; x < side; x++) {
      const col = moduleAt[x];
      const dark = row >= 0 && row < matrix.size && col >= 0 && col < matrix.size && isDark(matrix, row, col);
      const i = (y * side + x) * 4;
      const v = dark ? 0 : 255;
      out[i] = v;
      out[i + 1] = v;
      out[i + 2] = v;
      out[i + 3] = 255;
    }
  }
  return out;
}
