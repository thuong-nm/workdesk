// Bytes, text and base64 for the tools: UTF-8 both ways, standard and URL-safe base64, hex. Pure functions, no DOM.

const ENCODER = new TextEncoder();

export const utf8Encode = (text: string): Uint8Array => ENCODER.encode(text);

/** The bytes as UTF-8 text, or `null` when they are not valid UTF-8 (binary data). */
export function utf8Decode(bytes: Uint8Array): string | null {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
}

const STANDARD = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const URL_SAFE = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';

/** Base64 of `bytes`: the standard alphabet with `=` padding, or URL-safe (`-_`) with or without padding. */
export function bytesToBase64(bytes: Uint8Array, { urlSafe = false, pad = !urlSafe }: { urlSafe?: boolean; pad?: boolean } = {}): string {
  const abc = urlSafe ? URL_SAFE : STANDARD;
  const out: string[] = [];
  let i = 0;
  for (; i + 2 < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | (bytes[i + 1] << 8) | bytes[i + 2];
    out.push(abc[n >> 18], abc[(n >> 12) & 63], abc[(n >> 6) & 63], abc[n & 63]);
  }
  const rest = bytes.length - i;
  if (rest === 1) {
    const n = bytes[i] << 16;
    out.push(abc[n >> 18], abc[(n >> 12) & 63]);
    if (pad) out.push('==');
  } else if (rest === 2) {
    const n = (bytes[i] << 16) | (bytes[i + 1] << 8);
    out.push(abc[n >> 18], abc[(n >> 12) & 63], abc[(n >> 6) & 63]);
    if (pad) out.push('=');
  }
  return out.join('');
}

const VALUES = (() => {
  const v = new Int16Array(128).fill(-1);
  for (let i = 0; i < 64; i++) v[STANDARD.charCodeAt(i)] = i;
  v['-'.charCodeAt(0)] = 62;
  v['_'.charCodeAt(0)] = 63;
  return v;
})();

export type Base64Result =
  | { ok: true; bytes: Uint8Array }
  /** `index`: the first character that is not base64, in the text as given; `char` is it. */
  | { ok: false; error: 'badChar'; index: number; char: string }
  /** The text stops in the middle of a byte (one character too many, or too few). */
  | { ok: false; error: 'badLength' };

/**
 * Decodes base64 in either alphabet (`+/` or `-_`), with or without `=` padding; spaces and line breaks are ignored,
 * and so is a `data:…;base64,` prefix.
 */
export function base64ToBytes(text: string): Base64Result {
  let start = 0;
  const comma = text.indexOf(',');
  if (/^\s*data:[^,]*;base64,/i.test(text.slice(0, comma + 1))) start = comma + 1;
  const values: number[] = [];
  let padding = 0;
  for (let i = start; i < text.length; i++) {
    const c = text[i];
    if (c === ' ' || c === '\n' || c === '\r' || c === '\t') continue;
    if (c === '=') {
      padding++;
      continue;
    }
    const code = c.charCodeAt(0);
    const v = code < 128 ? VALUES[code] : -1;
    if (v < 0 || padding > 0) return { ok: false, error: 'badChar', index: i, char: c };
    values.push(v);
  }
  if (values.length % 4 === 1 || padding > 2) return { ok: false, error: 'badLength' };
  const bytes = new Uint8Array(Math.floor((values.length * 3) / 4));
  let o = 0;
  for (let i = 0; i < values.length; i += 4) {
    const n = (values[i] << 18) | (values[i + 1] << 12) | ((values[i + 2] ?? 0) << 6) | (values[i + 3] ?? 0);
    bytes[o++] = n >> 16;
    if (i + 2 < values.length) bytes[o++] = (n >> 8) & 255;
    if (i + 3 < values.length) bytes[o++] = n & 255;
  }
  return { ok: true, bytes };
}

export const bytesToHex = (bytes: Uint8Array, upper = false): string => {
  let s = '';
  for (const b of bytes) s += b.toString(16).padStart(2, '0');
  return upper ? s.toUpperCase() : s;
};
