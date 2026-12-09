import { base64ToBytes, bytesToBase64 } from './bytes';

const random = (n: number) => Uint8Array.from({ length: n }, (_, i) => (i * 7919 + (i >> 3)) & 255);

/** Base64 the slow, obvious way: one btoa over the whole binary string. */
const reference = (bytes: Uint8Array) => btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(''));

describe('bytesToBase64', () => {
  it('pads, or writes the URL-safe alphabet without padding', () => {
    expect(bytesToBase64(new Uint8Array([]))).toBe('');
    expect(bytesToBase64(new Uint8Array([0xfb]))).toBe('+w==');
    expect(bytesToBase64(new Uint8Array([0xfb, 0xff]))).toBe('+/8=');
    expect(bytesToBase64(new Uint8Array([0xfb, 0xff]), { urlSafe: true })).toBe('-_8');
    expect(bytesToBase64(new Uint8Array([0xfb, 0xff]), { urlSafe: true, pad: true })).toBe('-_8=');
  });

  it('is the same across chunk boundaries', () => {
    for (const n of [24575, 24576, 24577, 3 * 24576 + 2]) {
      const bytes = random(n);
      expect(bytesToBase64(bytes)).toBe(reference(bytes));
    }
  });
});

describe('base64ToBytes', () => {
  it('round-trips a long input', () => {
    const bytes = random(100_000);
    const back = base64ToBytes(bytesToBase64(bytes, { urlSafe: true }));
    expect(back).toEqual({ ok: true, bytes });
  });

  it('says where the first bad character is, and when the text is cut off', () => {
    expect(base64ToBytes('QUJD\nRA==')).toEqual({ ok: true, bytes: new Uint8Array([65, 66, 67, 68]) });
    expect(base64ToBytes('QU*D')).toEqual({ ok: false, error: 'badChar', index: 2, char: '*' });
    expect(base64ToBytes('QUJDR')).toEqual({ ok: false, error: 'badLength' });
  });
});
