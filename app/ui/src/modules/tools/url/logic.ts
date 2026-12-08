// Percent-encoding both ways, and a URL taken apart. Decoding is done here rather than by decodeURIComponent so that
// a malformed sequence is reported where it is and why (a stray %, bytes that aren't UTF-8).
import { utf8Decode } from '../lib/bytes';

/** `component`: a value inside a URL (encodeURIComponent); `whole`: a URL, keeping its / ? & = # (encodeURI). */
export type UrlKind = 'component' | 'whole';

/** The offset of the first lone surrogate in `text` (half of a character, which no URL can hold), or -1. */
function loneSurrogate(text: string): number {
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    if (c >= 0xd800 && c <= 0xdbff) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) i++;
      else return i;
    } else if (c >= 0xdc00 && c <= 0xdfff) return i;
  }
  return -1;
}

export type EncodeResult = { ok: true; text: string } | { ok: false; index: number };

export function encodeUrl(text: string, kind: UrlKind): EncodeResult {
  const bad = loneSurrogate(text);
  if (bad >= 0) return { ok: false, index: bad };
  return { ok: true, text: kind === 'component' ? encodeURIComponent(text) : encodeURI(text) };
}

export interface UrlDecodeError {
  /** `badPercent`: a % not followed by two hex digits; `badUtf8`: escaped bytes that are not UTF-8 text. */
  code: 'badPercent' | 'badUtf8';
  /** Offset of the `%` that starts it. */
  index: number;
  /** The sequence at fault (`%zz`, `%C3%28`). */
  found: string;
}

export type DecodeResult = { ok: true; text: string } | { ok: false; error: UrlDecodeError };

/** What decodeURI leaves escaped, since decoding them would change what the URL means. */
const RESERVED = ';/?:@&=+$,#';

const hexByte = (text: string, at: number): number => (/^[0-9a-fA-F]{2}$/.test(text.slice(at + 1, at + 3)) ? parseInt(text.slice(at + 1, at + 3), 16) : -1);

/** Bytes in a UTF-8 sequence that starts with `lead`, or 0 when `lead` can't start one. */
const sequenceLength = (lead: number) => (lead >= 0xc2 && lead <= 0xdf ? 2 : lead >= 0xe0 && lead <= 0xef ? 3 : lead >= 0xf0 && lead <= 0xf4 ? 4 : 0);

/**
 * Decodes `%XX` sequences as UTF-8. `whole` keeps the escapes of reserved characters, like decodeURI; `plus` reads
 * `+` as a space (form encoding, application/x-www-form-urlencoded).
 */
export function decodeUrl(text: string, kind: UrlKind, plus: boolean): DecodeResult {
  const out: string[] = [];
  const special = plus ? /[%+]/g : /%/g;
  let i = 0;
  for (;;) {
    special.lastIndex = i;
    const m = special.exec(text);
    if (!m) break;
    const at = m.index;
    out.push(text.slice(i, at));
    if (text[at] === '+') {
      out.push(' ');
      i = at + 1;
      continue;
    }
    const lead = hexByte(text, at);
    if (lead < 0) return { ok: false, error: { code: 'badPercent', index: at, found: text.slice(at, at + 3) } };
    if (lead < 0x80) {
      const c = String.fromCharCode(lead);
      out.push(kind === 'whole' && RESERVED.includes(c) ? text.slice(at, at + 3) : c);
      i = at + 3;
      continue;
    }
    const length = sequenceLength(lead);
    const bytes = [lead];
    let j = at + 3;
    while (bytes.length < length) {
      const b = text[j] === '%' ? hexByte(text, j) : -1;
      if (b < 0 || (b & 0xc0) !== 0x80) break;
      bytes.push(b);
      j += 3;
    }
    const decoded = bytes.length === length ? utf8Decode(Uint8Array.from(bytes)) : null;
    if (decoded === null) return { ok: false, error: { code: 'badUtf8', index: at, found: text.slice(at, Math.max(j, at + 3)) } };
    out.push(decoded);
    i = j;
  }
  out.push(text.slice(i));
  return { ok: true, text: out.join('') };
}

export interface UrlParts {
  scheme: string;
  user: string;
  password: string;
  host: string;
  port: string;
  path: string;
  /** Every query parameter decoded, in order, repeated names kept. */
  query: [name: string, value: string][];
  fragment: string;
}

/** decodeURIComponent, or the text as it is when it isn't validly encoded. */
function decodeLoose(text: string): string {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
}

/**
 * The parts of `text` when it is one absolute URL (`scheme://…`, or `mailto:`, `tel:`, `urn:`), otherwise null.
 * Values are decoded; the host is as the URL standard gives it (an international name in its xn-- form).
 */
export function urlParts(text: string): UrlParts | null {
  const s = text.trim();
  if (!/^[a-z][a-z0-9+.-]*:\/\/|^(?:mailto|tel|urn):/i.test(s) || /[\r\n]/.test(s)) return null;
  let url: URL;
  try {
    url = new URL(s);
  } catch {
    return null;
  }
  return {
    scheme: url.protocol.slice(0, -1),
    user: decodeLoose(url.username),
    password: decodeLoose(url.password),
    host: url.hostname,
    port: url.port,
    path: decodeLoose(url.pathname),
    query: [...url.searchParams],
    fragment: decodeLoose(url.hash.slice(1)),
  };
}
