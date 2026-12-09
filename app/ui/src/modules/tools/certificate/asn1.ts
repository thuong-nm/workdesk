// A small, strict DER reader: just what reading an X.509 certificate needs. Every length is checked against the
// bytes that are really there and against the element around it, nesting is bounded, and nothing is read past the
// end; a problem is a DerError carrying the byte offset (into the bytes given) where it was found, so a damaged
// certificate says what is wrong and where instead of throwing something vague. BER leniencies (indefinite lengths,
// lengths in more bytes than needed, constructed strings, padded integers) are refused: certificates are DER, and the
// signature covers exactly those bytes.

export type TagClass = 'universal' | 'application' | 'context' | 'private';

/** One element: offsets into `buf`, where its tag starts, where its content starts, and where it ends (exclusive). */
export interface Der {
  buf: Uint8Array;
  start: number;
  content: number;
  end: number;
  cls: TagClass;
  constructed: boolean;
  tag: number;
  /** How deeply it is nested (the outermost element is 0). */
  depth: number;
}

/** What an element is expected to be. */
export interface Kind {
  cls: TagClass;
  tag: number;
  constructed: boolean;
}

export type DerProblem =
  /** The element at `at` needs `need` bytes (header and content; unknown when its header is cut) but `have` remain. */
  | { code: 'truncated'; at: number; need: number | null; have: number }
  /** The element at `at` is longer (`need`, unknown when its header is cut) than what is left (`have`) of the element around it. */
  | { code: 'overrun'; at: number; need: number | null; have: number }
  /** An indefinite length (BER), at `at`. */
  | { code: 'indefinite'; at: number }
  /** A length that takes more than 4 bytes (or the reserved 0xFF), at `at`. */
  | { code: 'hugeLength'; at: number }
  /** A length written in more bytes than needed (BER, not DER), at `at`. */
  | { code: 'longLength'; at: number }
  /** A tag number written in a form DER doesn't allow, or too large, at `at`. */
  | { code: 'badTag'; at: number }
  /** Nested more than MAX_DEPTH deep, at `at`. */
  | { code: 'tooDeep'; at: number }
  /** `found` where `expected` should be. */
  | { code: 'unexpected'; at: number; expected: string; found: string }
  /** The element around ends (at `at`) where `expected` should come. */
  | { code: 'missing'; at: number; expected: string }
  /** `count` more bytes after what the structure holds, from `at`. */
  | { code: 'extra'; at: number; count: number }
  /** A value of `type` whose content is not valid for it (an empty or padded INTEGER, a malformed OID…). */
  | { code: 'badValue'; at: number; type: string }
  /** A time that is not YYMMDDHHMMSSZ (UTCTime) or YYYYMMDDHHMMSS[.fff]Z (GeneralizedTime), or not a real date. */
  | { code: 'badTime'; at: number; text: string };

export class DerError extends Error {
  /** The X.509 field being read when it happened ("validity"), filled in by whoever knows it. */
  field: string | null = null;
  constructor(readonly problem: DerProblem) {
    super(problem.code);
  }
}

/** Certificates nest about ten deep; anything past this is not one (and must not exhaust the stack). */
export const MAX_DEPTH = 32;

const CLASSES: readonly TagClass[] = ['universal', 'application', 'context', 'private'];

/**
 * Reads the element starting at `at`, which must end by `limit` (the end of the element around it, or of the
 * bytes). `depth` is its nesting level.
 */
export function readElement(buf: Uint8Array, at: number, limit: number, depth = 0): Der {
  if (depth > MAX_DEPTH) throw new DerError({ code: 'tooDeep', at });
  const cut = (): never => {
    throw new DerError({ code: limit >= buf.length ? 'truncated' : 'overrun', at, need: null, have: limit - at });
  };
  let p = at;
  if (p >= limit) cut();
  const first = buf[p++];
  const cls = CLASSES[first >> 6];
  const constructed = (first & 0x20) !== 0;
  let tag = first & 0x1f;
  if (tag === 0x1f) {
    // High tag number: base 128, most significant first, no leading 0x80, and only for numbers above 30.
    tag = 0;
    for (let i = 0; ; i++) {
      if (p >= limit) cut();
      const b = buf[p++];
      if ((i === 0 && b === 0x80) || i >= 4) throw new DerError({ code: 'badTag', at });
      tag = tag * 128 + (b & 0x7f);
      if ((b & 0x80) === 0) break;
    }
    if (tag < 31) throw new DerError({ code: 'badTag', at });
  }
  if (p >= limit) cut();
  const lengthAt = p;
  const l = buf[p++];
  let length = l;
  if (l === 0x80) throw new DerError({ code: 'indefinite', at: lengthAt });
  if (l > 0x80) {
    const n = l & 0x7f;
    if (n > 4) throw new DerError({ code: 'hugeLength', at: lengthAt });
    if (p + n > limit) cut();
    length = 0;
    for (let i = 0; i < n; i++) length = length * 256 + buf[p++];
    // DER: the long form only for 128 and up, in as few bytes as it takes.
    if (length < 0x80 || buf[lengthAt + 1] === 0) throw new DerError({ code: 'longLength', at: lengthAt });
  }
  const end = p + length;
  if (end > limit) {
    throw new DerError({ code: limit >= buf.length ? 'truncated' : 'overrun', at, need: end - at, have: limit - at });
  }
  return { buf, start: at, content: p, end, cls, constructed, tag, depth };
}

/** The elements inside a constructed one, which must fill it exactly. */
export function children(d: Der): Der[] {
  const out: Der[] = [];
  for (let at = d.content; at < d.end; ) {
    const child = readElement(d.buf, at, d.end, d.depth + 1);
    out.push(child);
    at = child.end;
  }
  return out;
}

/** The element's content bytes (a view, not a copy). */
export const contentOf = (d: Der): Uint8Array => d.buf.subarray(d.content, d.end);
/** The whole element, tag and length included. */
export const encodingOf = (d: Der): Uint8Array => d.buf.subarray(d.start, d.end);

const UNIVERSAL_NAMES: Record<number, string> = {
  1: 'BOOLEAN',
  2: 'INTEGER',
  3: 'BIT STRING',
  4: 'OCTET STRING',
  5: 'NULL',
  6: 'OBJECT IDENTIFIER',
  10: 'ENUMERATED',
  12: 'UTF8String',
  16: 'SEQUENCE',
  17: 'SET',
  18: 'NumericString',
  19: 'PrintableString',
  20: 'TeletexString',
  21: 'VideotexString',
  22: 'IA5String',
  23: 'UTCTime',
  24: 'GeneralizedTime',
  25: 'GraphicString',
  26: 'VisibleString',
  27: 'GeneralString',
  28: 'UniversalString',
  30: 'BMPString',
};

/** An element kind as ASN.1 writes it: "SEQUENCE", "[0]", "[APPLICATION 2]", "tag 31". */
export function kindName(k: Kind): string {
  const base =
    k.cls === 'universal' ? (UNIVERSAL_NAMES[k.tag] ?? `tag ${k.tag}`) : k.cls === 'context' ? `[${k.tag}]` : `[${k.cls.toUpperCase()} ${k.tag}]`;
  // SEQUENCE and SET are always constructed, the other universal types primitive in DER: say so when one isn't.
  if (k.cls === 'universal' && k.constructed !== (k.tag === 16 || k.tag === 17)) return `${k.constructed ? 'constructed' : 'primitive'} ${base}`;
  return base;
}

const universal = (tag: number): Kind => ({ cls: 'universal', tag, constructed: tag === 16 || tag === 17 });
export const BOOLEAN = universal(1);
export const INTEGER = universal(2);
export const BIT_STRING = universal(3);
export const OCTET_STRING = universal(4);
export const NULL = universal(5);
export const OID = universal(6);
export const SEQUENCE = universal(16);
export const SET = universal(17);
/** A context-specific tag, `[n]`. */
export const ctx = (tag: number, constructed: boolean): Kind => ({ cls: 'context', tag, constructed });

export const isKind = (d: Der | undefined, k: Kind): boolean => !!d && d.cls === k.cls && d.tag === k.tag && d.constructed === k.constructed;

/** Throws unless `d` is of kind `k`. */
export function expectKind(d: Der, k: Kind, expected = kindName(k)): Der {
  if (!isKind(d, k)) throw new DerError({ code: 'unexpected', at: d.start, expected, found: kindName(d) });
  return d;
}

/** The elements of a SEQUENCE (or SET) one after another, as a structure says they come. */
export class Cursor {
  private i = 0;
  readonly items: Der[];
  constructor(readonly parent: Der) {
    this.items = children(parent);
  }
  /** The next element, which must be of kind `k` (`expected` names it in an error). */
  next(k: Kind, expected = kindName(k)): Der {
    const d = this.items[this.i];
    if (!d) throw new DerError({ code: 'missing', at: this.parent.end, expected });
    this.i++;
    return expectKind(d, k, expected);
  }
  /** The next element whatever it is (an ANY). */
  any(expected: string): Der {
    const d = this.items[this.i];
    if (!d) throw new DerError({ code: 'missing', at: this.parent.end, expected });
    this.i++;
    return d;
  }
  /** The next element if it is of kind `k`, else nothing (and it stays next). */
  optional(k: Kind): Der | undefined {
    const d = this.items[this.i];
    if (!d || !isKind(d, k)) return undefined;
    this.i++;
    return d;
  }
  get more(): boolean {
    return this.i < this.items.length;
  }
  /** Nothing may be left. */
  done(): void {
    const d = this.items[this.i];
    if (d) throw new DerError({ code: 'extra', at: d.start, count: this.parent.end - d.start });
  }
}

/** A cursor over `d`, which must be a SEQUENCE (or `k`). */
export function sequence(d: Der, expected = 'SEQUENCE', k: Kind = SEQUENCE): Cursor {
  return new Cursor(expectKind(d, k, expected));
}

/**
 * Reads the one element that must fill `buf` from `start` to `end` exactly (an extension's value, a key in a BIT
 * STRING), at nesting `depth`.
 */
export function readOnly(buf: Uint8Array, start: number, end: number, depth: number): Der {
  const d = readElement(buf, start, end, depth);
  if (d.end !== end) throw new DerError({ code: 'extra', at: d.end, count: end - d.end });
  return d;
}

const bad = (d: Der, type: string): never => {
  throw new DerError({ code: 'badValue', at: d.start, type });
};

/** An INTEGER's content (two's complement, big-endian): never empty, never padded with a needless leading byte. */
export function integerBytes(d: Der): Uint8Array {
  const c = contentOf(d);
  if (c.length === 0) bad(d, 'INTEGER');
  if (c.length > 1 && ((c[0] === 0 && c[1] < 0x80) || (c[0] === 0xff && c[1] >= 0x80))) bad(d, 'INTEGER');
  return c;
}

/** Two's complement bytes as a number. */
export function bigIntOf(bytes: Uint8Array): bigint {
  let n = 0n;
  for (const b of bytes) n = (n << 8n) | BigInt(b);
  if (bytes.length > 0 && bytes[0] >= 0x80) n -= 1n << BigInt(bytes.length * 8);
  return n;
}

export const integerOf = (d: Der): bigint => bigIntOf(integerBytes(d));

/** How many bits a non-negative big-endian number takes (leading zero bytes and bits don't count). */
export function bitLength(bytes: Uint8Array): number {
  let i = 0;
  while (i < bytes.length && bytes[i] === 0) i++;
  if (i === bytes.length) return 0;
  return (bytes.length - i - 1) * 8 + (32 - Math.clz32(bytes[i]));
}

/** An OBJECT IDENTIFIER in dotted form ("2.5.4.3"). Arcs may be any size (2.25.<uuid>). */
export function oidOf(d: Der): string {
  const c = contentOf(d);
  if (c.length === 0) bad(d, 'OBJECT IDENTIFIER');
  const arcs: bigint[] = [];
  let value = 0n;
  let fresh = true;
  for (const b of c) {
    // An arc never starts with 0x80: that would be a needless leading zero.
    if (fresh && b === 0x80) bad(d, 'OBJECT IDENTIFIER');
    fresh = false;
    value = (value << 7n) | BigInt(b & 0x7f);
    if ((b & 0x80) === 0) {
      arcs.push(value);
      value = 0n;
      fresh = true;
    }
  }
  // The last byte must end an arc.
  if (!fresh) bad(d, 'OBJECT IDENTIFIER');
  const first = arcs[0];
  const head = first < 40n ? `0.${first}` : first < 80n ? `1.${first - 40n}` : `2.${first - 80n}`;
  return [head, ...arcs.slice(1).map(String)].join('.');
}

/** A BOOLEAN: one byte. DER writes TRUE as 0xFF; any other non-zero byte is read as TRUE too, as OpenSSL does. */
export function booleanOf(d: Der): boolean {
  const c = contentOf(d);
  if (c.length !== 1) bad(d, 'BOOLEAN');
  return c[0] !== 0;
}

export function nullOf(d: Der): void {
  if (d.end !== d.content) bad(d, 'NULL');
}

/** A BIT STRING: its bytes and how many bits of the last one are unused (0–7). */
export function bitStringOf(d: Der): { bytes: Uint8Array; unused: number; start: number } {
  const c = contentOf(d);
  if (c.length === 0 || c[0] > 7 || (c.length === 1 && c[0] !== 0)) bad(d, 'BIT STRING');
  return { bytes: c.subarray(1), unused: c[0], start: d.content + 1 };
}

/** Bit `n` of a BIT STRING (bit 0 is the most significant bit of the first byte), as named-bit lists number them. */
export const bitSet = (bytes: Uint8Array, n: number): boolean => (n >> 3) < bytes.length && (bytes[n >> 3] & (0x80 >> (n & 7))) !== 0;

const latin1 = (bytes: Uint8Array): string => {
  let s = '';
  for (let i = 0; i < bytes.length; i += 8192) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 8192) as unknown as number[]);
  return s;
};

const days = (year: number, month: number) => [31, (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0 ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1];

/**
 * A UTCTime (YYMMDDHHMMSSZ; YY below 50 is 20YY, else 19YY, as RFC 5280 says) or a GeneralizedTime
 * (YYYYMMDDHHMMSS, optional fraction of a second, Z) as a Date. DER allows only these forms: always seconds, always Z.
 */
export function timeOf(d: Der): Date {
  const text = latin1(contentOf(d));
  const m = d.tag === 23 ? /^(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})Z$/.exec(text) : /^(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(?:\.(\d*[1-9]))?Z$/.exec(text);
  const fail = (): never => {
    throw new DerError({ code: 'badTime', at: d.start, text });
  };
  if (!m || d.cls !== 'universal' || (d.tag !== 23 && d.tag !== 24)) return fail();
  let year = Number(m[1]);
  if (d.tag === 23) year += year < 50 ? 2000 : 1900;
  const [month, day, hour, minute, second] = m.slice(2, 7).map(Number);
  if (month < 1 || month > 12 || day < 1 || day > days(year, month) || hour > 23 || minute > 59 || second > 59) fail();
  const ms = m[7] ? Number(m[7].slice(0, 3).padEnd(3, '0')) : 0;
  // Date.UTC would take years 0–99 as 1900–1999; setting the full year doesn't.
  const date = new Date(0);
  date.setUTCFullYear(year, month - 1, day);
  date.setUTCHours(hour, minute, second, ms);
  return date;
}

export const isTime = (d: Der): boolean => d.cls === 'universal' && !d.constructed && (d.tag === 23 || d.tag === 24);

const STRING_TAGS = new Set([12, 18, 19, 20, 21, 22, 25, 26, 27, 28, 30]);

/** Whether `d` is one of the character-string types. */
export const isString = (d: Der): boolean => d.cls === 'universal' && !d.constructed && STRING_TAGS.has(d.tag);

/**
 * The text of a character string: UTF8String as UTF-8, BMPString as UTF-16BE, UniversalString as UTF-32BE,
 * TeletexString and the other old 8-bit types as Latin-1. PrintableString and IA5String should be ASCII; when a
 * certificate puts UTF-8 in them anyway (it happens) it is read as UTF-8, else as Latin-1. `tag` is the string
 * type, for a string under an implicit tag (an IA5String dNSName is `[2]`).
 */
export function stringOf(d: Der, tag = d.tag): string {
  const c = contentOf(d);
  const name = UNIVERSAL_NAMES[tag] ?? 'string';
  switch (tag) {
    case 12: {
      try {
        return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(c);
      } catch {
        return bad(d, name);
      }
    }
    case 30: {
      if (c.length % 2 !== 0) bad(d, name);
      const units: number[] = [];
      for (let i = 0; i < c.length; i += 2) units.push((c[i] << 8) | c[i + 1]);
      let s = '';
      for (let i = 0; i < units.length; i += 8192) s += String.fromCharCode(...units.slice(i, i + 8192));
      return s;
    }
    case 28: {
      if (c.length % 4 !== 0) bad(d, name);
      let s = '';
      for (let i = 0; i < c.length; i += 4) {
        const cp = ((c[i] << 24) | (c[i + 1] << 16) | (c[i + 2] << 8) | c[i + 3]) >>> 0;
        if (cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) bad(d, name);
        s += String.fromCodePoint(cp);
      }
      return s;
    }
    case 18:
    case 19:
    case 22:
    case 26: {
      if (c.every((b) => b < 0x80)) return latin1(c);
      try {
        return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(c);
      } catch {
        return latin1(c);
      }
    }
    default:
      return latin1(c);
  }
}

export const octetsOf = (d: Der): Uint8Array => contentOf(d);
