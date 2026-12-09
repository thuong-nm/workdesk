import { describe, expect, it } from 'vitest';
import { fitsCanvas, fitSize, kindOfMime, renameFor, sniffImage } from './image';

const bytes = (...parts: (number[] | string)[]) =>
  new Uint8Array(parts.flatMap((p) => (typeof p === 'string' ? [...p].map((c) => c.charCodeAt(0)) : p)));
const text = (s: string) => new TextEncoder().encode(s);
/** An ISO media `ftyp` box: major brand, minor version, compatible brands. */
const ftyp = (major: string, ...compatible: string[]) => {
  const size = 16 + 4 * compatible.length;
  return bytes([0, 0, 0, size], 'ftyp', major, [0, 0, 0, 0], ...compatible, [0, 0, 0, 8], 'meta');
};

describe('sniffImage', () => {
  it('knows the kinds by their first bytes', () => {
    expect(sniffImage(bytes([0x89], 'PNG', [0x0d, 0x0a, 0x1a, 0x0a, 0, 0]))).toBe('png');
    expect(sniffImage(bytes([0xff, 0xd8, 0xff, 0xe0]))).toBe('jpeg');
    expect(sniffImage(bytes('GIF89a', [1, 0]))).toBe('gif');
    expect(sniffImage(bytes('GIF87a'))).toBe('gif');
    expect(sniffImage(bytes('RIFF', [0, 0, 0, 0], 'WEBPVP8 '))).toBe('webp');
    expect(sniffImage(bytes('BM', new Array(30).fill(0)))).toBe('bmp');
    expect(sniffImage(bytes([0, 0, 1, 0, 1, 0]))).toBe('ico');
    expect(sniffImage(bytes('II*', [0]))).toBe('tiff');
    expect(sniffImage(bytes('MM', [0], '*'))).toBe('tiff');
  });

  it('tells AVIF from HEIC by the brands', () => {
    expect(sniffImage(ftyp('avif', 'mif1', 'miaf'))).toBe('avif');
    expect(sniffImage(ftyp('mif1', 'avif'))).toBe('avif');
    expect(sniffImage(ftyp('heic', 'mif1', 'heic'))).toBe('heic');
    expect(sniffImage(ftyp('mif1', 'heic'))).toBe('heic');
    expect(sniffImage(ftyp('isom', 'mp41'))).toBeNull();
  });

  it('finds an SVG after a declaration, a comment or a byte order mark', () => {
    expect(sniffImage(text('<svg xmlns="http://www.w3.org/2000/svg"/>'))).toBe('svg');
    expect(sniffImage(text('\uFEFF  <?xml version="1.0"?>\n<!-- made by hand -->\n<svg width="1" height="1"></svg>'))).toBe('svg');
    expect(sniffImage(text('<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x">\n<svg>'))).toBe('svg');
    expect(sniffImage(text('<html><body>svg</body></html>'))).toBeNull();
    expect(sniffImage(text('just <svg> in text'))).toBeNull();
  });

  it('says nothing for other files, short ones included', () => {
    expect(sniffImage(new Uint8Array())).toBeNull();
    expect(sniffImage(bytes('BM'))).toBeNull();
    expect(sniffImage(bytes([0, 0, 1, 0, 0, 0]))).toBeNull();
    expect(sniffImage(bytes('PK', [3, 4]))).toBeNull();
    expect(sniffImage(text('%PDF-1.7'))).toBeNull();
  });
});

describe('kindOfMime', () => {
  it('reads the usual names and their aliases', () => {
    expect(kindOfMime('image/png')).toBe('png');
    expect(kindOfMime(' IMAGE/JPG ')).toBe('jpeg');
    expect(kindOfMime('image/svg+xml')).toBe('svg');
    expect(kindOfMime('image/vnd.microsoft.icon')).toBe('ico');
    expect(kindOfMime('image/heif')).toBe('heic');
    expect(kindOfMime('text/plain')).toBeNull();
  });
});

describe('sizes', () => {
  it('shrinks to fit, keeping the shape, and never grows', () => {
    expect(fitSize(4000, 3000, 1000)).toEqual({ width: 1000, height: 750 });
    expect(fitSize(3000, 4000, 1000)).toEqual({ width: 750, height: 1000 });
    expect(fitSize(800, 600, 1000)).toEqual({ width: 800, height: 600 });
    expect(fitSize(10_000, 1, 100)).toEqual({ width: 100, height: 1 });
  });

  it('knows what a canvas holds', () => {
    expect(fitsCanvas(1, 1)).toBe(true);
    expect(fitsCanvas(10_000, 10_000)).toBe(true);
    expect(fitsCanvas(16_385, 1)).toBe(false);
    expect(fitsCanvas(12_000, 12_000)).toBe(false);
    expect(fitsCanvas(0, 10)).toBe(false);
  });

  it('renames for the new kind', () => {
    expect(renameFor('photo.HEIC', 'png')).toBe('photo.png');
    expect(renameFor('archive.tar.gz', 'jpeg')).toBe('archive.tar.jpg');
    expect(renameFor('README', 'webp')).toBe('README.webp');
    expect(renameFor('.hidden', 'png')).toBe('.hidden.png');
    expect(renameFor('', 'png')).toBe('image.png');
  });
});
