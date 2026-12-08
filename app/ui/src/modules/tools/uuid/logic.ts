// UUIDs (RFC 9562): making version 4 (random) and version 7 (Unix time in milliseconds, then random bits, in order
// within a batch), writing them in the usual variations, and reading one back. Pure functions; randomness is passed
// in, so tests can fix it.

/** Fills `bytes` with random values (crypto.getRandomValues in the app). */
export type RandomFill = (bytes: Uint8Array<ArrayBuffer>) => void;

export const cryptoFill: RandomFill = (bytes) => {
  crypto.getRandomValues(bytes);
};

const HEX = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));

/** The standard form: 32 lower-case hex digits, hyphens after 8, 12, 16 and 20. */
export function bytesToUuid(b: Uint8Array): string {
  let s = '';
  for (let i = 0; i < 16; i++) {
    if (i === 4 || i === 6 || i === 8 || i === 10) s += '-';
    s += HEX[b[i]];
  }
  return s;
}

/** A version 4 UUID: 122 random bits. */
export function uuidV4(fill: RandomFill = cryptoFill): string {
  const b = new Uint8Array(16);
  fill(b);
  b[6] = (b[6] & 0x0f) | 0x40;
  b[8] = (b[8] & 0x3f) | 0x80;
  return bytesToUuid(b);
}

const RANDOM_BITS = 74n; // rand_a (12) + rand_b (62)
const RANDOM_LIMIT = 1n << RANDOM_BITS;
const MAX_MS = 2 ** 48 - 1;

function randomBigInt(bytes: number, fill: RandomFill): bigint {
  const b = new Uint8Array(bytes);
  fill(b);
  let n = 0n;
  for (const x of b) n = (n << 8n) | BigInt(x);
  return n;
}

function v7Bytes(ms: number, random: bigint): Uint8Array {
  const b = new Uint8Array(16);
  let t = ms;
  for (let i = 5; i >= 0; i--) {
    b[i] = t % 256;
    t = Math.floor(t / 256);
  }
  const randA = Number(random >> 62n);
  const randB = random & ((1n << 62n) - 1n);
  b[6] = 0x70 | (randA >> 8);
  b[7] = randA & 0xff;
  b[8] = 0x80 | Number(randB >> 56n);
  for (let i = 0; i < 7; i++) b[15 - i] = Number((randB >> BigInt(8 * i)) & 0xffn);
  return b;
}

/**
 * Version 7 UUIDs, `count` of them in increasing order: the 48-bit Unix time in milliseconds, then 74 random bits.
 * Within one millisecond (or if the clock goes back) the random part of the next one is the last one's plus a random
 * step (RFC 9562 §6.2, method 2); should it overflow, the time moves on a millisecond.
 */
export function uuidV7Batch(count: number, now: () => number = Date.now, fill: RandomFill = cryptoFill): string[] {
  const out: string[] = [];
  let lastMs = -1;
  let last = 0n;
  for (let i = 0; i < count; i++) {
    let ms = Math.min(MAX_MS, Math.max(0, Math.floor(now())));
    let random: bigint;
    if (ms > lastMs) random = randomBigInt(10, fill) >> 6n; // 80 random bits, 74 kept
    else {
      ms = lastMs;
      random = last + 1n + randomBigInt(4, fill);
      if (random >= RANDOM_LIMIT) {
        ms = Math.min(MAX_MS, ms + 1);
        random = randomBigInt(10, fill) >> 7n; // start low in the new millisecond, leaving room to count up
      }
    }
    lastMs = ms;
    last = random;
    out.push(bytesToUuid(v7Bytes(ms, random)));
  }
  return out;
}

export type Version = '4' | '7';

export function generateUuids(count: number, version: Version, now: () => number = Date.now, fill: RandomFill = cryptoFill): string[] {
  return version === '7' ? uuidV7Batch(count, now, fill) : Array.from({ length: count }, () => uuidV4(fill));
}

export interface Style {
  upper: boolean;
  hyphens: boolean;
  braces: boolean;
}

/** A standard-form UUID written in the chosen style: `{6BA7B810-9DAD-11D1-80B4-00C04FD430C8}`… */
export function styleUuid(uuid: string, { upper, hyphens, braces }: Style): string {
  let s = hyphens ? uuid : uuid.replace(/-/g, '');
  if (upper) s = s.toUpperCase();
  return braces ? `{${s}}` : s;
}

export type Variant = 'ncs' | 'rfc' | 'microsoft' | 'future';

export interface UuidInfo {
  /** The standard form. */
  uuid: string;
  /** The nil UUID (all zeros) and the max UUID (all ones) are neither a version nor a variant. */
  special: 'nil' | 'max' | null;
  variant: Variant;
  /** The version field (0–15); it means something only in the RFC 9562 variant. */
  version: number;
  /** When it was made, in milliseconds since 1970, for versions 1, 6 and 7. */
  time: number | null;
}

export type ReadError =
  /** `index`: where `char` is in the text as given. */
  | { code: 'badChar'; index: number; char: string }
  /** Not 32 hex digits; `digits`: how many there are. */
  | { code: 'badLength'; digits: number }
  /** 32 hex digits, but hyphens elsewhere than 8-4-4-4-12. */
  | { code: 'badHyphens' };

export type ReadResult = { ok: true; info: UuidInfo } | { ok: false; error: ReadError };

/** 100-nanosecond intervals between 1582-10-15 (the Gregorian calendar's first day) and 1970-01-01. */
const GREGORIAN_OFFSET = 0x01b21dd213814000n;

/**
 * Reads a UUID: hex digits in either case, with hyphens in the standard places or none, optionally in braces or after
 * `urn:uuid:`. `null` for a blank input.
 */
export function readUuid(input: string): ReadResult | null {
  const text = input.trim();
  if (!text) return null;
  const lead = input.length - input.trimStart().length;
  let start = 0;
  let end = text.length;
  if (/^urn:uuid:/i.test(text)) start = 9;
  if (text[start] === '{' && text[end - 1] === '}') {
    start++;
    end--;
  }
  let hex = '';
  const hyphens: number[] = [];
  for (let i = start; i < end; i++) {
    const c = text[i];
    if (c === '-') hyphens.push(i - start);
    else if (/[0-9a-f]/i.test(c)) hex += c.toLowerCase();
    else return { ok: false, error: { code: 'badChar', index: lead + i, char: String.fromCodePoint(text.codePointAt(i)!) } };
  }
  if (hex.length !== 32) return { ok: false, error: { code: 'badLength', digits: hex.length } };
  if (hyphens.length > 0 && hyphens.join() !== '8,13,18,23') return { ok: false, error: { code: 'badHyphens' } };

  const b = Uint8Array.from({ length: 16 }, (_, i) => parseInt(hex.slice(2 * i, 2 * i + 2), 16));
  const uuid = bytesToUuid(b);
  const special = /^0+$/.test(hex) ? 'nil' : /^f+$/.test(hex) ? 'max' : null;
  const v = b[8] >> 5;
  const variant: Variant = v < 4 ? 'ncs' : v < 6 ? 'rfc' : v === 6 ? 'microsoft' : 'future';
  const version = b[6] >> 4;
  let time: number | null = null;
  if (!special && variant === 'rfc') {
    const big = (from: number, to: number) => BigInt(`0x${hex.slice(from, to)}`);
    if (version === 7) time = Number(big(0, 12));
    else if (version === 1 || version === 6) {
      // v1: time_low (32 bits), time_mid (16), time_high (12); v6 puts the same 60 bits the other way round.
      const ticks =
        version === 1
          ? ((big(13, 16) << 48n) | (big(8, 12) << 32n) | big(0, 8))
          : ((big(0, 8) << 28n) | (big(8, 12) << 12n) | big(13, 16));
      const t = ticks - GREGORIAN_OFFSET;
      // Whole milliseconds, rounded down (BigInt division rounds towards zero).
      time = Number(t / 10_000n - (t < 0n && t % 10_000n !== 0n ? 1n : 0n));
    }
  }
  return { ok: true, info: { uuid, special, variant, version, time } };
}
