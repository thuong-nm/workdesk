import { describe, expect, it } from 'vitest';
import {
  canHold,
  DEFAULT_QUALITY,
  MAX_HELD_BYTES,
  MAX_IMAGES,
  optionsKey,
  outputFile,
  roomFor,
  settleOptions,
  sizeChange,
  targetSize,
  totals,
  whyUnreadable,
  type ConvertOptions,
} from './logic';

const OPTIONS: ConvertOptions = { format: 'png', quality: DEFAULT_QUALITY, resize: 'none', width: 1920, height: 1080, scale: 50 };

describe('the size an image is drawn at', () => {
  it('keeps its own size', () => {
    expect(targetSize(4000, 3000, OPTIONS)).toEqual({ width: 4000, height: 3000, fits: true });
  });

  it('shrinks to fit the box, keeping its shape, and never enlarges', () => {
    const fit = { ...OPTIONS, resize: 'fit' as const };
    expect(targetSize(4000, 3000, fit)).toEqual({ width: 1440, height: 1080, fits: true });
    expect(targetSize(3000, 4000, fit)).toEqual({ width: 810, height: 1080, fits: true });
    expect(targetSize(3840, 1000, fit)).toEqual({ width: 1920, height: 500, fits: true });
    expect(targetSize(800, 600, fit)).toEqual({ width: 800, height: 600, fits: true });
    // Rounded, and never under a pixel.
    expect(targetSize(1001, 333, { ...fit, width: 500, height: 500 })).toEqual({ width: 500, height: 166, fits: true });
    expect(targetSize(10_000, 2, { ...fit, width: 100, height: 100 })).toEqual({ width: 100, height: 1, fits: true });
  });

  it('scales by a percentage, which may enlarge', () => {
    const scale = { ...OPTIONS, resize: 'scale' as const };
    expect(targetSize(1001, 501, { ...scale, scale: 50 })).toEqual({ width: 501, height: 251, fits: true });
    expect(targetSize(100, 50, { ...scale, scale: 250 })).toEqual({ width: 250, height: 125, fits: true });
    expect(targetSize(300, 1, { ...scale, scale: 10 })).toEqual({ width: 30, height: 1, fits: true });
  });

  it('says when a canvas cannot be that big', () => {
    expect(targetSize(20_000, 100, OPTIONS).fits).toBe(false);
    expect(targetSize(8000, 8000, { ...OPTIONS, resize: 'scale', scale: 200 })).toEqual({ width: 16_000, height: 16_000, fits: false });
    expect(targetSize(20_000, 100, { ...OPTIONS, resize: 'fit' }).fits).toBe(true);
  });
});

describe('the options', () => {
  it('are brought into their ranges as whole numbers', () => {
    expect(settleOptions({ ...OPTIONS, quality: 0, width: 0, height: 99_999, scale: 12.6 })).toEqual({
      ...OPTIONS,
      quality: 1,
      width: 1,
      height: 16_384,
      scale: 13,
    });
    expect(settleOptions({ ...OPTIONS, quality: Number.NaN, scale: 1000 })).toMatchObject({ quality: 1, scale: 400 });
  });

  it('key a result by only what changes it', () => {
    expect(optionsKey(OPTIONS)).toBe('png');
    expect(optionsKey({ ...OPTIONS, quality: 50 })).toBe('png');
    expect(optionsKey({ ...OPTIONS, format: 'jpeg' })).toBe('jpeg q90');
    expect(optionsKey({ ...OPTIONS, format: 'webp', quality: 75, resize: 'fit' })).toBe('webp q75 fit 1920x1080');
    expect(optionsKey({ ...OPTIONS, resize: 'scale', width: 1 })).toBe('png scale 50%');
  });
});

describe('names and totals', () => {
  it('names a converted image after its file, with the new extension', () => {
    expect(outputFile('photo.HEIC', 'jpeg')).toEqual({ name: 'photo.jpg', filter: { name: 'JPEG', extensions: ['jpg', 'jpeg'] } });
    expect(outputFile('logo.svg', 'png')).toEqual({ name: 'logo.png', filter: { name: 'PNG', extensions: ['png'] } });
    expect(outputFile('', 'webp').name).toBe('image.webp');
  });

  it('keeps converted images up to the memory limit', () => {
    expect(canHold(0, MAX_HELD_BYTES)).toBe(true);
    expect(canHold(MAX_HELD_BYTES - 10, 10)).toBe(true);
    expect(canHold(MAX_HELD_BYTES - 10, 11)).toBe(false);
    expect(canHold(MAX_HELD_BYTES, 0)).toBe(true);
  });

  it('takes images up to the limit', () => {
    expect(roomFor(0, 3)).toBe(3);
    expect(roomFor(MAX_IMAGES - 2, 5)).toBe(2);
    expect(roomFor(MAX_IMAGES, 1)).toBe(0);
  });

  it('adds up the converted images, and counts the failed ones apart', () => {
    expect(
      totals([
        { before: 1000, after: 250 },
        { before: 3000, after: 750 },
        { before: 500, after: null },
        { before: 800, after: undefined },
      ]),
    ).toEqual({ done: 2, failed: 1, before: 4000, after: 1000 });
    expect(sizeChange(4000, 1000)).toBe(-0.75);
    expect(sizeChange(100, 150)).toBe(0.5);
    expect(sizeChange(0, 10)).toBe(0);
  });

  it('tells a kind this system lacks from a damaged file', () => {
    expect(whyUnreadable('heic')).toBe('cantRead');
    expect(whyUnreadable('jpeg')).toBe('damaged');
    expect(whyUnreadable(null)).toBe('notImage');
  });
});
