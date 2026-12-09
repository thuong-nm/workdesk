// Reading a QR code from an image's pixels with jsQR (pure JS, so it runs in the tool's worker and in tests alike).
// jsQR reads byte segments as UTF-8 only; text in another encoding (an old code in Latin-1, the standard's default,
// or one that names Shift JIS with an ECI) comes back empty, so its bytes are decoded again here.
import jsQRImport from 'jsqr';

/**
 * jsqr is CommonJS marked `__esModule`. Vite's dev server and vitest give its default import as the function, but the
 * production build (Rolldown, in this `"type": "module"` package) gives `module.exports`, `{ default: jsQR }`: take
 * whichever came.
 */
const jsQR: typeof jsQRImport = (jsQRImport as unknown as { default?: typeof jsQRImport }).default ?? jsQRImport;

export interface ScanInput {
  /** RGBA, `width` × `height`. */
  data: Uint8ClampedArray;
  width: number;
  height: number;
}

export interface Point {
  x: number;
  y: number;
}

export interface Found {
  text: string;
  /** The encoding the text was read in when it wasn't UTF-8 (a WHATWG label: "iso-8859-1", "shift_jis"), else null. */
  encoding: string | null;
  version: number;
  /** The code's outer corners in the scanned pixels: top left, top right, bottom right, bottom left. */
  corners: [Point, Point, Point, Point];
}

/** ECI assignment numbers (ISO/IEC 18004, AIM ECI) and the encodings TextDecoder knows them by. */
const ECI_ENCODINGS: Record<number, string> = {
  1: 'iso-8859-1',
  3: 'iso-8859-1',
  4: 'iso-8859-2',
  5: 'iso-8859-3',
  6: 'iso-8859-4',
  7: 'iso-8859-5',
  8: 'iso-8859-6',
  9: 'iso-8859-7',
  10: 'iso-8859-8',
  11: 'windows-874',
  13: 'iso-8859-13',
  15: 'iso-8859-15',
  20: 'shift_jis',
  21: 'windows-1250',
  22: 'windows-1251',
  23: 'windows-1252',
  24: 'windows-1256',
  25: 'utf-16be',
  28: 'big5',
  29: 'gb18030',
  30: 'euc-kr',
};

/** The latest ECI's encoding, or the standard's default (ISO 8859-1). */
function decodeBytes(bytes: number[], eci: number | null): { text: string; encoding: string } {
  const encoding = (eci !== null && ECI_ENCODINGS[eci]) || 'iso-8859-1';
  try {
    return { text: new TextDecoder(encoding).decode(Uint8Array.from(bytes)), encoding };
  } catch {
    return { text: new TextDecoder('iso-8859-1').decode(Uint8Array.from(bytes)), encoding: 'iso-8859-1' };
  }
}

type AnyChunk = { type: string; text?: string; bytes?: number[]; assignmentNumber?: number };

/** The first QR code jsQR finds in the pixels (dark on light or light on dark), or null. */
export function readQr({ data, width, height }: ScanInput): Found | null {
  const code = jsQR(data, width, height, { inversionAttempts: 'attemptBoth' });
  if (!code) return null;
  let text = '';
  let encoding: string | null = null;
  let eci: number | null = null;
  for (const chunk of code.chunks as AnyChunk[]) {
    if (chunk.type === 'eci') eci = chunk.assignmentNumber ?? null;
    else if (chunk.type === 'byte' && chunk.bytes && chunk.bytes.length > 0 && !chunk.text) {
      const decoded = decodeBytes(chunk.bytes, eci);
      text += decoded.text;
      encoding = decoded.encoding;
    } else text += chunk.text ?? '';
  }
  const l = code.location;
  return {
    text,
    encoding,
    version: code.version,
    corners: [l.topLeftCorner, l.topRightCorner, l.bottomRightCorner, l.bottomLeftCorner].map(({ x, y }) => ({ x, y })) as Found['corners'],
  };
}
