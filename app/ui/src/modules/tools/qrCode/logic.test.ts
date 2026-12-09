import { describe, expect, it } from 'vitest';
import { create } from 'qrcode';
import { LEVELS, MAX_CAPACITY, makeQr, pngSide, qrPath, qrPixels, qrSvg, textMode, type Level, type Matrix } from './logic';
import { readQr } from './read';

/** Makes the code of `text` and reads it back from its pixels, with jsQR, as the Read side does. */
function roundTrip(text: string, level: Level, margin = 4, perModule = 3) {
  const made = makeQr(text, level);
  if (!made.ok) throw new Error(`did not fit: ${text.length}`);
  const side = (made.qr.matrix.size + 2 * margin) * perModule;
  return { made: made.qr, read: readQr({ data: qrPixels(made.qr.matrix, margin, side), width: side, height: side }) };
}

/** A 3 × 3 matrix to check the drawing by hand: X X . / . X . / X . X */
const SMALL: Matrix = { size: 3, modules: Uint8Array.from([1, 1, 0, 0, 1, 0, 1, 0, 1]) };

describe('makeQr', () => {
  it('picks the smallest version and says which modes it used', () => {
    const hello = makeQr('hello', 'M');
    expect(hello.ok && hello.qr.version).toBe(1);
    expect(hello.ok && hello.qr.matrix.size).toBe(21);
    expect(hello.ok && hello.qr.segments).toEqual([{ mode: 'byte', length: 5 }]);
    const digits = makeQr('0123456789', 'H');
    expect(digits.ok && digits.qr.segments).toEqual([{ mode: 'numeric', length: 10 }]);
    const upper = makeQr('HELLO WORLD', 'Q');
    expect(upper.ok && upper.qr.segments).toEqual([{ mode: 'alphanumeric', length: 11 }]);
    // Text goes as UTF-8: "Tiếng Việt" is 14 bytes.
    const vietnamese = makeQr('Tiếng Việt', 'L');
    expect(vietnamese.ok && vietnamese.qr.segments).toEqual([{ mode: 'byte', length: 14 }]);
  });

  it('knows the mode a whole text is counted in', () => {
    expect(textMode('2026')).toBe('numeric');
    expect(textMode('HTTP://A.B/C $%*+-.:')).toBe('alphanumeric');
    expect(textMode('https://a.b')).toBe('byte');
    expect(textMode('你好')).toBe('byte');
  });

  it('holds exactly the capacity the table gives, in every mode and at every level', () => {
    const chars = { numeric: '7', alphanumeric: 'A', byte: 'a' } as const;
    for (const mode of ['numeric', 'alphanumeric', 'byte'] as const) {
      for (const level of LEVELS) {
        const limit = MAX_CAPACITY[mode][level];
        const fits = makeQr(chars[mode].repeat(limit), level);
        expect(fits.ok && fits.qr.version, `${mode} ${level}`).toBe(40);
        const over = makeQr(chars[mode].repeat(limit + 1), level);
        expect(over.ok ? null : over.error, `${mode} ${level}`).toMatchObject({ code: 'tooLong', mode, length: limit + 1, limit, level });
      }
    }
  });

  it('names the lower level a text too long for its level fits at, the most protective first', () => {
    const r = makeQr('a'.repeat(2000), 'H');
    expect(r.ok ? null : r.error).toEqual({ code: 'tooLong', mode: 'byte', length: 2000, limit: 1273, level: 'H', fitsAt: 'M' });
  });

  it('counts UTF-8 bytes, and says when no level holds the text', () => {
    const r = makeQr('đ'.repeat(1500), 'M');
    expect(r.ok ? null : r.error).toEqual({ code: 'tooLong', mode: 'byte', length: 3000, limit: 2331, level: 'M', fitsAt: null });
  });

  it('lets the library mix modes when that is what makes a text fit', () => {
    // 2,900 digits and 100 letters: too many bytes for level L in byte mode alone, but they fit as mixed segments.
    const text = `${'1'.repeat(2900)}${'x'.repeat(100)}`;
    expect(makeQr(text, 'L').ok).toBe(true);
    // 5,600 bytes, far over the byte table's 2,953 at level L, yet it fits there as digits and bytes.
    const tooLong = makeQr(`${'1'.repeat(5000)}${'x'.repeat(600)}`, 'H');
    expect(tooLong.ok ? null : tooLong.error).toMatchObject({ mode: 'byte', length: 5600, limit: 1273, fitsAt: 'L' });
  });
});

describe('drawing the code', () => {
  it('draws each run of dark modules in a row as one rectangle, inside the margin', () => {
    expect(qrPath(SMALL, 1)).toBe('M1 1h2v1h-2zM2 2h1v1h-1zM1 3h1v1h-1zM3 3h1v1h-1z');
    expect(qrPath(SMALL, 0)).toBe('M0 0h2v1h-2zM1 1h1v1h-1zM0 2h1v1h-1zM2 2h1v1h-1z');
  });

  it('writes an SVG file: one path, black on a white square, at the size asked for', () => {
    const svg = qrSvg(SMALL, 2, 512);
    expect(svg).toBe(
      '<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 7 7" shape-rendering="crispEdges">' +
        '<rect width="7" height="7" fill="white"/><path fill="black" d="M2 2h2v1h-2zM3 3h1v1h-1zM2 4h1v1h-1zM4 4h1v1h-1z"/></svg>\n',
    );
    const big = makeQr('https://example.com/', 'M');
    expect(big.ok && qrSvg(big.qr.matrix, 4, 256).match(/<path/g)).toHaveLength(1);
  });

  it('paints pixels black on white, opaque, a module to the nearest pixel', () => {
    // 5 modules (3 + a margin of 1 each side) over 10 pixels: 2 pixels a module.
    const px = qrPixels(SMALL, 1, 10);
    const at = (x: number, y: number) => px[(y * 10 + x) * 4];
    expect(px.length).toBe(400);
    expect([at(0, 0), at(1, 1)]).toEqual([255, 255]); // the margin
    expect([at(2, 2), at(3, 3), at(4, 2), at(6, 2)]).toEqual([0, 0, 0, 255]); // X X .
    expect([at(2, 4), at(4, 4), at(6, 6)]).toEqual([255, 0, 0]); // . X . / X . X
    expect(px.filter((_, i) => i % 4 === 3).every((a) => a === 255)).toBe(true);
    // 5 modules over 7 pixels: modules of 1 or 2 pixels, never lost. Pixel row 3 is the middle row, ". X .".
    const uneven = qrPixels(SMALL, 1, 7);
    expect([...Array(7).keys()].map((x) => uneven[(3 * 7 + x) * 4])).toEqual([255, 255, 255, 0, 0, 255, 255]);
  });

  it('grows the PNG to a pixel per module at least', () => {
    expect(pngSide(SMALL, 4, 128)).toBe(128);
    expect(pngSide({ size: 177, modules: new Uint8Array(177 * 177) }, 4, 128)).toBe(185);
  });
});

describe('reading back what was made', () => {
  const texts = [
    'Hello, Workdesk!',
    'https://example.com/path?q=qr%20code&lang=vi#top',
    'Tiếng Việt có dấu: Đường, nghiêng, ngã, hỏi.',
    '二维码：你好，世界！',
    'WIFI:T:WPA;S:Nhà\\;Tôi;P:p@ss\\:word;;',
    '0123456789',
  ];
  for (const text of texts) {
    it(`reads “${text}”`, () => {
      const { made, read } = roundTrip(text, 'M');
      expect(read?.text).toBe(text);
      expect(read?.version).toBe(made.version);
      expect(read?.encoding).toBeNull();
    });
  }

  for (const level of LEVELS) {
    it(`reads a long text at level ${level}`, () => {
      const text = 'Lorem ipsum dolor sit amet, cà phê sữa đá 你好. '.repeat(20).slice(0, 1000);
      const { made, read } = roundTrip(text, level, 4, 3);
      expect(made.version).toBeGreaterThan(20);
      expect(read?.text).toBe(text);
    });
  }

  it('finds the code’s corners where it was drawn', () => {
    const { made, read } = roundTrip('corners', 'L', 4, 4);
    const end = (made.matrix.size + 8) * 4;
    const near = (a: number, b: number) => Math.abs(a - b) <= 2;
    const [tl, tr, br, bl] = read!.corners;
    // The code starts after the margin of 4 modules of 4 pixels, and ends as far from the other side.
    expect([near(tl.x, 16), near(tl.y, 16), near(tr.x, end - 16), near(tr.y, 16)]).toEqual([true, true, true, true]);
    expect([near(br.x, end - 16), near(br.y, end - 16), near(bl.x, 16), near(bl.y, end - 16)]).toEqual([true, true, true, true]);
  });

  it('reads a light code on a dark ground, and nothing in a blank image', () => {
    const made = makeQr('inverted', 'M');
    if (!made.ok) throw new Error('did not fit');
    const side = (made.qr.matrix.size + 8) * 3;
    const px = qrPixels(made.qr.matrix, 4, side);
    for (let i = 0; i < px.length; i += 4) px[i] = px[i + 1] = px[i + 2] = 255 - px[i];
    expect(readQr({ data: px, width: side, height: side })?.text).toBe('inverted');
    expect(readQr({ data: new Uint8ClampedArray(100 * 100 * 4).fill(255), width: 100, height: 100 })).toBeNull();
  });

  it('reads bytes that aren’t UTF-8 as Latin-1, the standard’s default', () => {
    const qr = create([{ mode: 'byte', data: Uint8Array.from([0x63, 0x61, 0x66, 0xe9]) }], { errorCorrectionLevel: 'M' });
    const matrix = { size: qr.modules.size, modules: Uint8Array.from(qr.modules.data) };
    const side = (matrix.size + 8) * 3;
    expect(readQr({ data: qrPixels(matrix, 4, side), width: side, height: side })).toMatchObject({ text: 'café', encoding: 'iso-8859-1' });
  });
});
