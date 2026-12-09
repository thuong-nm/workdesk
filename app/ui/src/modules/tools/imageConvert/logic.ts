// Image Converter: the size each image is drawn at, what each conversion is called, and the totals. Pure functions;
// the view decodes and encodes through ../lib/image.
import { fitsCanvas, IMAGE_KINDS, MAX_CANVAS_SIDE, renameFor, type ImageKind, type OutputKind } from '../lib/image';

/** Keep each image's size, fit it within a box (never enlarged), or scale it by a percentage (which may enlarge). */
export type Resize = 'none' | 'fit' | 'scale';
export const RESIZES: readonly Resize[] = ['none', 'fit', 'scale'];

export const MIN_QUALITY = 1;
export const MAX_QUALITY = 100;
export const DEFAULT_QUALITY = 90;
export const MIN_SIDE = 1;
export const MAX_SIDE = MAX_CANVAS_SIDE;
export const DEFAULT_SIDE = 1920;
export const MIN_SCALE = 1;
export const MAX_SCALE = 400;
export const DEFAULT_SCALE = 50;
/** The most images in the list at once: each converted one is held in memory until it is saved or cleared. */
export const MAX_IMAGES = 200;
/** The most bytes of converted images held at once; past it the next ones are not converted (D133). */
export const MAX_HELD_BYTES = 1024 * 1024 * 1024;

/** How every image is converted. */
export interface ConvertOptions {
  format: OutputKind;
  /** 1–100, for JPEG and WebP. */
  quality: number;
  resize: Resize;
  /** The box of `fit`, in pixels. */
  width: number;
  height: number;
  /** The percentage of `scale`. */
  scale: number;
}

const clampInt = (n: number, min: number, max: number) => (Number.isFinite(n) ? Math.min(max, Math.max(min, Math.round(n))) : min);

/** The options as a conversion uses them: whole numbers, brought into their ranges (what is typed may be outside). */
export function settleOptions(o: ConvertOptions): ConvertOptions {
  return {
    format: o.format,
    quality: clampInt(o.quality, MIN_QUALITY, MAX_QUALITY),
    resize: o.resize,
    width: clampInt(o.width, MIN_SIDE, MAX_SIDE),
    height: clampInt(o.height, MIN_SIDE, MAX_SIDE),
    scale: clampInt(o.scale, MIN_SCALE, MAX_SCALE),
  };
}

/** Whether `format` loses detail to be smaller, so has a quality. */
export const isLossy = (format: OutputKind): boolean => format !== 'png';

/**
 * What decides a conversion's result, as text: a result made under the same key is still right. Only what counts is
 * in it, so changing the quality of a PNG, or the box while keeping sizes, converts nothing again.
 */
export function optionsKey(o: ConvertOptions): string {
  const quality = isLossy(o.format) ? ` q${o.quality}` : '';
  const resize = o.resize === 'fit' ? ` fit ${o.width}x${o.height}` : o.resize === 'scale' ? ` scale ${o.scale}%` : '';
  return `${o.format}${quality}${resize}`;
}

/**
 * The size an image of `width` × `height` is drawn at: its own; shrunk to fit the box keeping its shape (a smaller
 * one keeps its size); or scaled. Rounded, at least 1 px a side. `fits`: whether a canvas can be that big.
 */
export function targetSize(width: number, height: number, o: Pick<ConvertOptions, 'resize' | 'width' | 'height' | 'scale'>): { width: number; height: number; fits: boolean } {
  let factor = 1;
  if (o.resize === 'fit') factor = Math.min(1, o.width / width, o.height / height);
  else if (o.resize === 'scale') factor = o.scale / 100;
  const w = factor === 1 ? width : Math.max(1, Math.round(width * factor));
  const h = factor === 1 ? height : Math.max(1, Math.round(height * factor));
  return { width: w, height: h, fits: fitsCanvas(w, h) };
}

/** What a converted image is saved as: its name with the new extension, and what the save dialog offers. */
export function outputFile(name: string, kind: OutputKind): { name: string; filter: { name: string; extensions: string[] } } {
  const { ext, name: kindName } = IMAGE_KINDS[kind];
  return { name: renameFor(name, kind), filter: { name: kindName, extensions: kind === 'jpeg' ? [ext, 'jpeg'] : [ext] } };
}

/** How many of `adding` images fit in a list that has `count`. */
export const roomFor = (count: number, adding: number): number => Math.max(0, Math.min(adding, MAX_IMAGES - count));

/**
 * Whether a converted image of `adding` bytes may be kept beside `held` bytes of others. Its own earlier result is
 * not in `held`, since this one replaces it.
 */
export const canHold = (held: number, adding: number): boolean => held + adding <= MAX_HELD_BYTES;

/** The change from `before` to `after` bytes, as a fraction (−0.42: 42 % smaller); 0 when there was nothing. */
export const sizeChange = (before: number, after: number): number => (before > 0 ? (after - before) / before : 0);

/** The images converted so far, their size before and after, and how many could not be. */
export interface Totals {
  done: number;
  failed: number;
  before: number;
  after: number;
}

/** Adds up what each image became: `after` is its new size, `null` if it failed, `undefined` if it is still to do. */
export function totals(items: readonly { before: number; after: number | null | undefined }[]): Totals {
  const sum: Totals = { done: 0, failed: 0, before: 0, after: 0 };
  for (const item of items) {
    if (item.after === null) sum.failed++;
    else if (item.after !== undefined) {
      sum.done++;
      sum.before += item.before;
      sum.after += item.after;
    }
  }
  return sum;
}

/** The kinds every webview reads; another kind that won't decode is one this system lacks, not a damaged file. */
const READ_KINDS: ReadonlySet<ImageKind> = new Set(['png', 'jpeg', 'gif', 'webp', 'bmp', 'ico', 'svg']);

/** Why an image of `kind` (from its bytes; `null`: none known) could not be decoded. */
export function whyUnreadable(kind: ImageKind | null): 'notImage' | 'cantRead' | 'damaged' {
  if (kind === null) return 'notImage';
  return READ_KINDS.has(kind) ? 'damaged' : 'cantRead';
}
