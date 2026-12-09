// The reader without a Worker (as in tests): it scans inline. jsdom has no canvas, so the image's pixels are made here.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { DecodedImage } from '../lib/image';
import { makeQr, qrPixels } from './logic';
import { FIRST_SIDE, QrReader, SECOND_SIDE, type ScanOutcome } from './runner';

const imagePixels = vi.hoisted(() => vi.fn());
vi.mock('../lib/image', async (orig) => ({ ...(await orig<typeof import('../lib/image')>()), imagePixels }));

const image = (width: number, height: number) => ({ image: {}, width, height, close: () => {} }) as unknown as DecodedImage;
const blank = (side: number) => ({ data: new Uint8ClampedArray(side * side * 4).fill(255), width: side, height: side });
function code(text: string) {
  const made = makeQr(text, 'M');
  if (!made.ok) throw new Error('did not fit');
  const side = (made.qr.matrix.size + 8) * 4;
  return { data: qrPixels(made.qr.matrix, 4, side), width: side, height: side };
}
const scan = (img: DecodedImage) => new Promise<ScanOutcome>((resolve) => new QrReader().scan(img, resolve));

beforeEach(() => {
  imagePixels.mockReset();
});

describe('QrReader', () => {
  it('finds a code, with the size of the pixels its corners are in', async () => {
    imagePixels.mockReturnValue(code('https://example.com/'));
    const outcome = await scan(image(500, 400));
    expect(outcome).toMatchObject({ kind: 'found', found: { text: 'https://example.com/' }, width: 132, height: 132 });
    expect(imagePixels).toHaveBeenCalledTimes(1);
    expect(imagePixels).toHaveBeenCalledWith(expect.anything(), FIRST_SIDE);
  });

  it('looks again, larger, in a big image where nothing was found at first', async () => {
    imagePixels.mockReturnValueOnce(blank(40)).mockReturnValueOnce(code('small code'));
    expect(await scan(image(4000, 3000))).toMatchObject({ kind: 'found', found: { text: 'small code' } });
    expect(imagePixels.mock.calls.map((c) => c[1])).toEqual([FIRST_SIDE, SECOND_SIDE]);
  });

  it('says nothing was found, looking once in an image no larger than the first size', async () => {
    imagePixels.mockReturnValue(blank(40));
    expect(await scan(image(FIRST_SIDE, 900))).toEqual({ kind: 'notFound' });
    expect(imagePixels).toHaveBeenCalledTimes(1);
  });

  it('passes on an image too big for a canvas', async () => {
    const { ImageError } = await import('../lib/image');
    imagePixels.mockImplementation(() => {
      throw new ImageError('tooBig');
    });
    expect(await scan(image(20000, 20000))).toEqual({ kind: 'imageError', code: 'tooBig' });
  });
});
