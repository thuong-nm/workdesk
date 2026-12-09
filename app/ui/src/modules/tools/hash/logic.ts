// Checksums of bytes: MD5, SHA-1, SHA-2, SHA-3 (@noble/hashes) and CRC32, or their HMACs with a key; formatting them,
// and checking an expected value against them.
import { hmac } from '@noble/hashes/hmac.js';
import { md5, sha1 } from '@noble/hashes/legacy.js';
import { sha256, sha384, sha512 } from '@noble/hashes/sha2.js';
import { sha3_256, sha3_512 } from '@noble/hashes/sha3.js';
import type { CHash } from '@noble/hashes/utils.js';
import { base64ToBytes, bytesToBase64, bytesToHex } from '../lib/bytes';
import type { WorkContext } from '../lib/workerRunner';
import { createCrc32 } from '../lib/crc32';

export const ALGORITHMS = ['md5', 'sha1', 'sha256', 'sha384', 'sha512', 'sha3_256', 'sha3_512', 'crc32'] as const;
export type Algorithm = (typeof ALGORITHMS)[number];

/** How each algorithm is usually written (the same in every language). */
export const ALGORITHM_NAMES: Record<Algorithm, string> = {
  md5: 'MD5',
  sha1: 'SHA-1',
  sha256: 'SHA-256',
  sha384: 'SHA-384',
  sha512: 'SHA-512',
  sha3_256: 'SHA3-256',
  sha3_512: 'SHA3-512',
  crc32: 'CRC32',
};

/** Digest sizes in bytes. */
const SIZES: Record<Algorithm, number> = { md5: 16, sha1: 20, sha256: 32, sha384: 48, sha512: 64, sha3_256: 32, sha3_512: 64, crc32: 4 };

const FUNCTIONS: Record<Exclude<Algorithm, 'crc32'>, CHash> = { md5, sha1, sha256, sha384, sha512, sha3_256, sha3_512 };

/** The algorithms computed: all of them, or with a key all but CRC32, which has no keyed (HMAC) form. */
export const algorithmsFor = (keyed: boolean): readonly Algorithm[] => (keyed ? ALGORITHMS.filter((a) => a !== 'crc32') : ALGORITHMS);

/** A row's name: "SHA-256", or "HMAC-SHA-256" with a key. */
export const algorithmLabel = (algorithm: Algorithm, keyed: boolean): string => (keyed ? `HMAC-${ALGORITHM_NAMES[algorithm]}` : ALGORITHM_NAMES[algorithm]);

export type Digests = Partial<Record<Algorithm, Uint8Array>>;

interface Hasher {
  update: (bytes: Uint8Array) => unknown;
  digest: () => Uint8Array;
}

/**
 * Every algorithm at once, fed piece by piece (a file read in chunks): plain hashes, or HMACs when `key` is given
 * (an empty key counts as none).
 */
export class HashSet {
  readonly keyed: boolean;
  private hashers: [Algorithm, Hasher][];

  constructor(key: Uint8Array | null) {
    this.keyed = !!key && key.length > 0;
    this.hashers = algorithmsFor(this.keyed).map((a): [Algorithm, Hasher] => {
      if (a === 'crc32') return [a, createCrc32()];
      return [a, key && this.keyed ? hmac.create(FUNCTIONS[a], key) : FUNCTIONS[a].create()];
    });
  }

  update(bytes: Uint8Array): void {
    for (const [, h] of this.hashers) h.update(bytes);
  }

  digest(): Digests {
    const out: Digests = {};
    for (const [a, h] of this.hashers) out[a] = h.digest();
    return out;
  }
}

/** The checksums (or HMACs, with a non-empty `key`) of `bytes`. */
export function hashBytes(bytes: Uint8Array, key: Uint8Array | null = null): Digests {
  const set = new HashSet(key);
  set.update(bytes);
  return set.digest();
}

/** Bytes read from a file at a time: big enough to be quick, small enough to report progress and stay light. */
export const CHUNK_BYTES = 4 * 1024 * 1024;

export interface BlobHashOptions {
  /** Called after each chunk with how much is done (0–1). */
  onProgress?: (fraction: number) => void;
  /** Checked after each read: `true` stops the run, which then resolves with `null`. */
  cancelled?: () => boolean;
  chunkBytes?: number;
}

/** Hashes `blob` a chunk at a time. Rejects when the file can't be read (moved or deleted since it was chosen). */
export async function hashBlob(blob: Blob, key: Uint8Array | null, options: BlobHashOptions = {}): Promise<Digests | null> {
  const { onProgress, cancelled, chunkBytes = CHUNK_BYTES } = options;
  const set = new HashSet(key);
  for (let at = 0; at < blob.size; at += chunkBytes) {
    const chunk = new Uint8Array(await blob.slice(at, at + chunkBytes).arrayBuffer());
    if (cancelled?.()) return null;
    set.update(chunk);
    onProgress?.(Math.min(1, (at + chunk.length) / blob.size));
  }
  return set.digest();
}

export type OutputFormat = 'hex' | 'hexUpper' | 'base64';

export function formatDigest(bytes: Uint8Array, format: OutputFormat): string {
  return format === 'base64' ? bytesToBase64(bytes) : bytesToHex(bytes, format === 'hexUpper');
}

/** An expected checksum as typed: how many hex digits it has when it is hex, and its bytes read as hex and as base64. */
export interface Expected {
  hexDigits: number | null;
  hex: Uint8Array | null;
  base64: Uint8Array | null;
}

const HEX = /^[0-9a-f]+$/i;
/** "sha256:", "SHA-256=", "sha384-" (subresource integrity) before the value. */
const ALGORITHM_PREFIX = /^(?:md5|sha-?1|sha-?(?:256|384|512)|sha3-(?:256|512)|crc-?32)[:=-]/i;
/** BSD style: "SHA256 (file.zip) = 9f86…". */
const BSD_LINE = /^[\w-]+\s*\(.*\)\s*=\s*(\S+)$/;

function hexBytes(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return bytes;
}

/**
 * Reads an expected checksum the way tools print one: bare hex in any case ("0x" allowed, bytes split by ":" or
 * spaces), base64, "sha256:…" / "sha384-…" prefixes, `sha256sum` lines ("<hex>  file") and BSD lines. `null` when
 * there is nothing to compare.
 */
export function parseExpected(text: string): Expected | null {
  let value = text.trim();
  if (!value) return null;
  const bsd = BSD_LINE.exec(value);
  if (bsd) value = bsd[1];
  const words = value.split(/\s+/);
  // Hex split into groups ("ab cd ef") is one value; a long first word is the hash of "<hash>  file.zip".
  if (words.every((w) => HEX.test(w))) value = words.join('');
  else if (words[0].length >= 8) value = words[0];
  value = value.replace(ALGORITHM_PREFIX, '');
  if (/^[0-9a-f]{2}(?::[0-9a-f]{2})+$/i.test(value)) value = value.replace(/:/g, '');
  const prefixed = /^0x/i.test(value);
  let hex = prefixed ? value.slice(2) : value;
  if (!HEX.test(hex)) hex = '';
  // A CRC32 printed as a number loses its leading zeros: "0x4c11db7", "4c11db7".
  if (hex && hex.length < 8 && (prefixed || hex.length >= 5)) hex = hex.padStart(8, '0');
  const decoded = prefixed ? null : base64ToBytes(value);
  return {
    hexDigits: hex ? hex.length : null,
    hex: hex && hex.length % 2 === 0 ? hexBytes(hex) : null,
    base64: decoded?.ok && decoded.bytes.length > 0 ? decoded.bytes : null,
  };
}

const equal = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, i) => v === b[i]);

export type Check =
  /** The value is this algorithm's. */
  | { kind: 'match'; algorithm: Algorithm }
  /**
   * No algorithm gives it. `like`: the algorithms whose output has its length. Its size is `hexDigits` when it is
   * hex, else `bytes` (read as base64).
   */
  | { kind: 'differs'; like: Algorithm[]; hexDigits: number | null; bytes: number }
  /** Neither hex nor base64. */
  | { kind: 'invalid' };

/** Compares `text` (see parseExpected) with `digests`; `null` when nothing is typed. */
export function checkExpected(text: string, digests: Digests): Check | null {
  const expected = parseExpected(text);
  if (!expected) return null;
  const computed = Object.entries(digests) as [Algorithm, Uint8Array][];
  for (const bytes of [expected.hex, expected.base64]) {
    if (!bytes) continue;
    const hit = computed.find(([, digest]) => equal(digest, bytes));
    if (hit) return { kind: 'match', algorithm: hit[0] };
  }
  if (expected.hexDigits !== null) {
    const digits = expected.hexDigits;
    const like = computed.filter(([a]) => SIZES[a] * 2 === digits).map(([a]) => a);
    return { kind: 'differs', like, hexDigits: digits, bytes: Math.floor(digits / 2) };
  }
  if (!expected.base64) return { kind: 'invalid' };
  const size = expected.base64.length;
  return { kind: 'differs', like: computed.filter(([a]) => SIZES[a] === size).map(([a]) => a), hexDigits: null, bytes: size };
}

/** A file to hash, with the key for HMACs. */
export interface FileHashInput {
  file: Blob;
  key: Uint8Array | null;
}

/** The digests of `input.file` (the worker's work, and the inline run's), reporting progress; throws when unreadable. */
export async function hashFile({ file, key }: FileHashInput, { progress, cancelled }: WorkContext): Promise<Digests> {
  // `null` only when cancelled, and then nobody reads the result.
  return (await hashBlob(file, key, { onProgress: progress, cancelled })) ?? {};
}
