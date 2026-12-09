// Compressing and decompressing with gzip, zlib or raw deflate. It uses only fflate's synchronous streams: its async API
// builds workers from blob: URLs, which the app's CSP refuses (big files go through our own worker, gzip.worker.ts).
// fflate neither checks the gzip and zlib checksums nor notices a cut-off header or trailer, so this does: a damaged
// or truncated file is said to be one instead of giving wrong bytes. A wrong format is named when it can be recognised.
import { Deflate, Gunzip, Gzip, Inflate, Unzlib, Zlib } from 'fflate';
import { crc32Update } from '../lib/crc32';
import { base64ToBytes, bytesToBase64, bytesToHex, utf8Decode, utf8Encode } from '../lib/bytes';
import type { WorkContext } from '../lib/workerRunner';

export type Format = 'gzip' | 'zlib' | 'deflate';
export const FORMATS: readonly Format[] = ['gzip', 'zlib', 'deflate'];

export const MIN_LEVEL = 1;
export const MAX_LEVEL = 9;
export const DEFAULT_LEVEL = 6;

/** A bigger file is not opened (it is read whole into memory). */
export const MAX_INPUT = 512_000_000;
/** A bigger result is not made: it is held in memory, and saving copies it once more on its way to the file. */
export const MAX_OUTPUT = 256_000_000;
/** In text mode the result is shown in a text box, on the UI thread: it stays small. */
export const TEXT_MAX_OUTPUT = 32_000_000;

/** Bytes pushed through a stream at a time, so progress can be reported. */
const CHUNK_BYTES = 1 << 20;

export const clampLevel = (level: number) => (Number.isFinite(level) ? Math.min(MAX_LEVEL, Math.max(MIN_LEVEL, Math.round(level))) : DEFAULT_LEVEL);

/** What a gzip header says about the data it holds. */
export interface GzipHeader {
  /** The original file's name, when it was kept. */
  name: string | null;
  comment: string | null;
  /** The original file's modification time, in seconds since 1970; 0 when not kept. */
  mtime: number;
  /** The header's size in bytes. */
  length: number;
}

/** What else the bytes seem to be, when they are not the chosen format. */
export type Detected = Format | 'zip' | 'bzip2' | 'xz' | 'zstd' | '7z' | 'base64' | 'text' | 'unknown';

/** Other formats' names (the same in every language). */
export const OTHER_NAMES: Record<'bzip2' | 'xz' | 'zstd' | '7z', string> = { bzip2: 'bzip2', xz: 'XZ', zstd: 'Zstandard', '7z': '7-Zip' };

export type GzipError =
  /** No bytes at all. */
  | { code: 'empty' }
  /** Not the chosen format; `found`: what it seems to be; `start`: its first bytes in hex. */
  | { code: 'wrongFormat'; found: Detected; start: string }
  /** The data stops before the end of the compressed stream, its header or its trailer. */
  | { code: 'truncated' }
  /** The compressed stream is broken. */
  | { code: 'corrupt' }
  /** It decompressed, but the checksum (gzip CRC-32 and size, zlib Adler-32) doesn't match. */
  | { code: 'checksum' }
  /** zlib data made with a preset dictionary. */
  | { code: 'dictionary' }
  /** The input (`input`) or the result would be bigger than `limit` bytes. */
  | { code: 'tooBig'; limit: number; input: boolean }
  /** Text mode: the base64 doesn't decode (the Base64 Text tool's errors). */
  | { code: 'badChar'; index: number; char: string }
  | { code: 'badLength' }
  /** File mode: the file could not be read, or the work died (out of memory). */
  | { code: 'read' }
  | { code: 'failed' };

export type JobResult =
  | {
      ok: true;
      bytes: Uint8Array;
      inputSize: number;
      /** Decompressing gzip: the first member's header. */
      header: GzipHeader | null;
      /** Decompressing gzip: how many members (gzip files joined end to end) there were. */
      members: number;
      /** Decompressing gzip: bytes after the end of the data, ignored. */
      trailing: number;
    }
  | { ok: false; error: GzipError };

export type GzipJob = { op: 'compress'; format: Format; level: number; filename?: string; mtime?: number } | { op: 'decompress'; format: Format };

/** Thrown from a stream's output handler to stop it when the result grows past its limit. */
class TooBig extends Error {}

const fail = (error: GzipError) => ({ ok: false as const, error });

function concat(chunks: Uint8Array[], total: number): Uint8Array {
  if (chunks.length === 1) return chunks[0];
  const out = new Uint8Array(total);
  let at = 0;
  for (const c of chunks) {
    out.set(c, at);
    at += c.length;
  }
  return out;
}

const latin1 = (bytes: Uint8Array) => {
  let s = '';
  for (const b of bytes) s += String.fromCharCode(b);
  return s;
};

/** Pushes `data` through `stream` a chunk at a time (one empty push for no data), reporting progress. */
function pushAll(stream: { push: (chunk: Uint8Array, final?: boolean) => void }, data: Uint8Array, onProgress?: (fraction: number) => void) {
  if (data.length === 0) stream.push(data, true);
  for (let at = 0; at < data.length; at += CHUNK_BYTES) {
    const end = Math.min(data.length, at + CHUNK_BYTES);
    stream.push(data.subarray(at, end), end === data.length);
    onProgress?.(end / data.length);
  }
}

export interface CompressOptions {
  format: Format;
  level: number;
  /** gzip: the original file's name, kept in the header (as UTF-8, the way gzip on Linux and macOS writes it). */
  filename?: string;
  /** gzip: the original file's modification time in ms; 0 or none: not kept. */
  mtime?: number;
}

/** Compresses `data`; fails only when the result would be over `maxOutput` bytes. */
export function compress(data: Uint8Array, options: CompressOptions, onProgress?: (fraction: number) => void, maxOutput = MAX_OUTPUT): JobResult {
  const level = clampLevel(options.level) as 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9;
  const chunks: Uint8Array[] = [];
  let total = 0;
  const ondata = (chunk: Uint8Array) => {
    total += chunk.length;
    if (total > maxOutput) throw new TooBig();
    chunks.push(chunk);
  };
  // fflate writes the name's UTF-16 code units as bytes: give it the UTF-8 bytes, one per code unit.
  const filename = options.filename ? latin1(utf8Encode(options.filename.replace(/\0/g, ''))) : undefined;
  const stream =
    options.format === 'gzip'
      ? new Gzip({ level, filename, mtime: options.mtime ?? 0 }, ondata)
      : options.format === 'zlib'
        ? new Zlib({ level }, ondata)
        : new Deflate({ level }, ondata);
  try {
    pushAll(stream, data, onProgress);
  } catch (e) {
    if (e instanceof TooBig) return fail({ code: 'tooBig', limit: maxOutput, input: false });
    throw e;
  }
  return { ok: true, bytes: concat(chunks, total), inputSize: data.length, header: null, members: 0, trailing: 0 };
}

/** Reads a gzip member's header at the start of `d`. */
export function parseGzipHeader(d: Uint8Array): { ok: true; header: GzipHeader } | { ok: false; error: 'notGzip' | 'truncated' | 'corrupt' } {
  if (d[0] !== 0x1f || (d.length > 1 && d[1] !== 0x8b)) return { ok: false, error: 'notGzip' };
  if (d.length < 10) return { ok: false, error: 'truncated' };
  const flags = d[3];
  // Method 8 (deflate) is the only one; the top three flag bits are reserved.
  if (d[2] !== 8 || flags & 0xe0) return { ok: false, error: 'corrupt' };
  let at = 10;
  if (flags & 4) {
    if (at + 2 > d.length) return { ok: false, error: 'truncated' };
    at += 2 + (d[at] | (d[at + 1] << 8));
  }
  const text = (): string | null | false => {
    const end = d.indexOf(0, at);
    if (end < 0) return false;
    const bytes = d.subarray(at, end);
    at = end + 1;
    return utf8Decode(bytes) ?? latin1(bytes);
  };
  const name = flags & 8 ? text() : null;
  const comment = flags & 16 ? text() : null;
  if (flags & 2) at += 2;
  if (name === false || comment === false || at > d.length) return { ok: false, error: 'truncated' };
  const mtime = (d[4] | (d[5] << 8) | (d[6] << 16) | (d[7] << 24)) >>> 0;
  return { ok: true, header: { name, comment, mtime, length: at } };
}

/** A zlib header: deflate (method 8) with a window of at most 32 KB, and the check bits right. */
const isZlibHeader = (d: Uint8Array) => d.length >= 2 && (d[0] & 15) === 8 && d[0] >> 4 <= 7 && ((d[0] << 8) | d[1]) % 31 === 0;

const startsWith = (d: Uint8Array, ...bytes: number[]) => d.length >= bytes.length && bytes.every((b, i) => d[i] === b);

/** How much of the data a format guess decompresses as a trial (kept small: deflate can expand a thousand times). */
const TRIAL_BYTES = 16_384;

/** Whether the start of `d` decompresses as zlib or raw deflate without an error (and, for deflate, gives bytes). */
function trial(d: Uint8Array, format: 'zlib' | 'deflate'): boolean {
  const part = d.subarray(0, TRIAL_BYTES);
  let out = 0;
  const count = (chunk: Uint8Array) => {
    out += chunk.length;
  };
  try {
    (format === 'zlib' ? new Unzlib(count) : new Inflate(count)).push(part, part.length === d.length);
  } catch {
    return false;
  }
  return format === 'zlib' || out > 0;
}

const BASE64_START = /^[A-Za-z0-9+/_-]{8,}/;

/** Whether `d` reads as text: valid UTF-8 (its start) with no control characters but tab, line breaks and form feed. */
function isText(d: Uint8Array): boolean {
  let text: string;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(d.subarray(0, 65_536), { stream: true });
  } catch {
    return false;
  }
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    if ((c < 32 && c !== 9 && c !== 10 && c !== 12 && c !== 13) || c === 127) return false;
  }
  return true;
}

/** What `d` seems to be, from its first bytes (and a trial decompression where a header can't tell). */
export function detect(d: Uint8Array): Detected {
  if (startsWith(d, 0x1f, 0x8b)) return 'gzip';
  if (startsWith(d, 0x50, 0x4b) && (d[2] === 3 || d[2] === 5 || d[2] === 7)) return 'zip';
  if (startsWith(d, 0x42, 0x5a, 0x68)) return 'bzip2';
  if (startsWith(d, 0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00)) return 'xz';
  if (startsWith(d, 0x28, 0xb5, 0x2f, 0xfd)) return 'zstd';
  if (startsWith(d, 0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c)) return '7z';
  if (isZlibHeader(d) && trial(d, 'zlib')) return 'zlib';
  if (isText(d)) {
    // Base64 of gzip starts "H4sI", of zlib "eJ", "eF", "eN"…: decode a little and look again.
    const start = BASE64_START.exec(latin1(d.subarray(0, 64)).replace(/\s/g, ''))?.[0];
    if (start) {
      const decoded = base64ToBytes(start.slice(0, start.length - (start.length % 4)));
      if (decoded.ok && (startsWith(decoded.bytes, 0x1f, 0x8b) || isZlibHeader(decoded.bytes))) return 'base64';
    }
    return 'text';
  }
  return trial(d, 'deflate') ? 'deflate' : 'unknown';
}

const wrongFormat = (d: Uint8Array): GzipError => ({ code: 'wrongFormat', found: detect(d), start: bytesToHex(d.subarray(0, 4)).replace(/(..)(?!$)/g, '$1 ') });

/** fflate's error code: 0 is "unexpected end of data", 6 "invalid header". */
function flateCode(e: unknown): number | undefined {
  const code = e instanceof Error ? (e as Error & { code?: unknown }).code : undefined;
  return typeof code === 'number' ? code : undefined;
}

/** A gzip trailer: CRC-32 and size (mod 2³²), little-endian. */
function gzipTrailer(crc: number, size: number): Uint8Array {
  const t = new Uint8Array(8);
  const view = new DataView(t.buffer);
  view.setUint32(0, crc, true);
  view.setUint32(4, size % 2 ** 32, true);
  return t;
}

const equalAt = (d: Uint8Array, at: number, want: Uint8Array) => at >= 0 && at + want.length <= d.length && want.every((b, i) => d[at + i] === b);

/** The last place in `d`, at or after `from`, where `want` starts; -1 when nowhere. */
function lastIndexOf(d: Uint8Array, want: Uint8Array, from: number): number {
  for (let at = d.length - want.length; at >= from; at--) if (d[at] === want[0] && equalAt(d, at, want)) return at;
  return -1;
}

/** Adler-32 (zlib's checksum), continued over `bytes` from `adler` (start with 1). */
export function adler32Update(adler: number, bytes: Uint8Array): number {
  let a = adler & 0xffff;
  let b = adler >>> 16;
  // 5552 bytes at most between reductions keep the sums exact in 32 bits.
  for (let i = 0; i < bytes.length; ) {
    const end = Math.min(bytes.length, i + 5552);
    for (; i < end; i++) {
      a += bytes[i];
      b += a;
    }
    a %= 65521;
    b %= 65521;
  }
  return ((b << 16) | a) >>> 0;
}

/** Whether `d` is a whole raw deflate stream (inflated a chunk at a time, the bytes dropped). */
function inflates(d: Uint8Array): boolean {
  try {
    pushAll(new Inflate(() => {}), d);
    return true;
  } catch {
    return false;
  }
}

/** Decompresses `data` as `format`, checking what fflate doesn't (see the top of this file). */
export function decompress(data: Uint8Array, format: Format, onProgress?: (fraction: number) => void, maxOutput = MAX_OUTPUT): JobResult {
  if (data.length === 0) return fail({ code: 'empty' });
  let header: GzipHeader | null = null;
  if (format === 'gzip') {
    const parsed = parseGzipHeader(data);
    if (!parsed.ok) return fail(parsed.error === 'notGzip' ? wrongFormat(data) : { code: parsed.error });
    header = parsed.header;
  } else if (format === 'zlib') {
    if (!isZlibHeader(data)) return fail(data.length < 2 && (data[0] & 15) === 8 ? { code: 'truncated' } : wrongFormat(data));
    if (data[1] & 0x20) return fail({ code: 'dictionary' });
  } else if (startsWith(data, 0x1f, 0x8b) || (isZlibHeader(data) && trial(data, 'zlib'))) {
    // Raw deflate never starts like gzip or zlib (its first byte is a block header): it is one of those.
    return fail(wrongFormat(data));
  }

  const chunks: Uint8Array[] = [];
  let total = 0;
  // gzip: each member's CRC-32 and size are checked against its own trailer.
  let member = { start: 0, headerLength: header?.length ?? 0, crc: 0, size: 0 };
  const finished: (typeof member & { end: number })[] = [];
  let adler = 1;
  const ondata = (chunk: Uint8Array) => {
    total += chunk.length;
    if (total > maxOutput) throw new TooBig();
    chunks.push(chunk);
    if (format === 'gzip') {
      member.crc = crc32Update(member.crc, chunk);
      member.size += chunk.length;
    } else if (format === 'zlib') adler = adler32Update(adler, chunk);
  };

  let trailingJunk = false;
  try {
    if (format === 'gzip') {
      const stream = new Gunzip(ondata);
      // A new member starts at `offset`: the one before it has given all its bytes.
      stream.onmember = (offset) => {
        finished.push({ ...member, end: offset });
        const next = parseGzipHeader(data.subarray(offset));
        member = { start: offset, headerLength: next.ok ? next.header.length : 10, crc: 0, size: 0 };
      };
      pushAll(stream, data, onProgress);
    } else pushAll(format === 'zlib' ? new Unzlib(ondata) : new Inflate(ondata), data, onProgress);
  } catch (e) {
    if (e instanceof TooBig) return fail({ code: 'tooBig', limit: maxOutput, input: false });
    const code = flateCode(e);
    if (format === 'deflate') {
      // Raw deflate has no header to check first: plain text or another format fails here.
      const found = detect(data);
      if (found !== 'deflate' && found !== 'unknown') return fail({ code: 'wrongFormat', found, start: '' });
    }
    // After a complete gzip member, bytes that aren't another member: junk after the end (checked below).
    if (format === 'gzip' && code === 6) trailingJunk = true;
    else if (code === 0 || (format === 'zlib' && code === 6)) return fail({ code: 'truncated' });
    else return fail({ code: 'corrupt' });
  }

  let trailing = 0;
  if (format === 'gzip') {
    for (const m of finished) if (!equalAt(data, m.end - 8, gzipTrailer(m.crc, m.size))) return fail({ code: 'checksum' });
    const want = gzipTrailer(member.crc, member.size);
    const bodyStart = member.start + member.headerLength;
    const at = equalAt(data, data.length - 8, want) ? data.length - 8 : lastIndexOf(data, want, bodyStart);
    if (at >= 0) trailing = data.length - (at + 8);
    else {
      // No matching trailer. Its 8 bytes are there (and wrong) only if the stream still inflates without them.
      const present = bodyStart <= data.length - 8 && inflates(data.subarray(bodyStart, data.length - 8));
      return fail({ code: present ? 'checksum' : 'truncated' });
    }
    if (trailingJunk && trailing === 0) return fail({ code: 'corrupt' });
  } else if (format === 'zlib') {
    const want = new Uint8Array(4);
    new DataView(want.buffer).setUint32(0, adler);
    if (!equalAt(data, data.length - 4, want)) return fail({ code: 'checksum' });
  }
  return { ok: true, bytes: concat(chunks, total), inputSize: data.length, header, members: format === 'gzip' ? finished.length + 1 : 0, trailing };
}

/** Runs `job` on `data` (in the worker, or inline). */
export function runJob(data: Uint8Array, job: GzipJob, onProgress?: (fraction: number) => void, maxOutput = MAX_OUTPUT): JobResult {
  return job.op === 'compress'
    ? compress(data, { format: job.format, level: job.level, filename: job.filename, mtime: job.mtime }, onProgress, maxOutput)
    : decompress(data, job.format, onProgress, maxOutput);
}

export type TextResult =
  | { ok: true; output: string; bytes: Uint8Array; inputSize: number; header: GzipHeader | null; trailing: number; members: number; binary: boolean }
  | { ok: false; error: GzipError };

/** Text mode, compressing: UTF-8 text in, base64 of the compressed bytes out (no name or time in a gzip header). */
export function compressText(text: string, format: Format, level: number): TextResult {
  const result = compress(utf8Encode(text), { format, level }, undefined, TEXT_MAX_OUTPUT);
  if (!result.ok) return result;
  return { ...result, output: bytesToBase64(result.bytes), binary: false };
}

/**
 * Text mode, decompressing: base64 in (as the Base64 Text tool reads it), UTF-8 text out. Bytes that aren't text
 * give `binary` and no output, to be saved instead.
 */
export function decompressText(base64: string, format: Format): TextResult {
  const decoded = base64ToBytes(base64);
  if (!decoded.ok) return fail(decoded.error === 'badChar' ? { code: 'badChar', index: decoded.index, char: decoded.char } : { code: 'badLength' });
  const result = decompress(decoded.bytes, format, undefined, TEXT_MAX_OUTPUT);
  if (!result.ok) return result;
  const text = utf8Decode(result.bytes);
  return { ...result, output: text ?? '', binary: text === null };
}

const EXTENSIONS: Record<Format, string> = { gzip: 'gz', zlib: 'zz', deflate: 'deflate' };

/** The compressed file's name: `notes.txt` → `notes.txt.gz` (`.zz` for zlib, `.deflate` for raw deflate). */
export const compressedName = (name: string, format: Format) => `${name || 'data'}.${EXTENSIONS[format]}`;

/** What the save dialog offers for a compressed file. */
export const compressedFilter = (format: Format) => ({ name: format === 'deflate' ? 'Deflate' : format === 'zlib' ? 'zlib' : 'GZIP', extensions: [EXTENSIONS[format]] });

/** The last part of a path, without the folders (a gzip header may hold one). */
const baseName = (path: string) => path.split(/[\\/]/).pop() ?? '';

/**
 * The decompressed file's name: the original name kept in the gzip header, else the file's name without its
 * extension (`.tgz` gives `.tar`, `.svgz` `.svg`), else the name with `.out`.
 */
export function decompressedName(name: string, format: Format, header: GzipHeader | null): string {
  const kept = header?.name ? baseName(header.name).trim() : '';
  if (kept && kept !== '.' && kept !== '..') return kept;
  const lower = name.toLowerCase();
  const swaps: [string, string][] =
    format === 'gzip' ? [['.tgz', '.tar'], ['.svgz', '.svg'], ['.gz', ''], ['.gzip', '']] : format === 'zlib' ? [['.zz', ''], ['.zlib', ''], ['.z', '']] : [['.deflate', '']];
  for (const [ext, to] of swaps) if (lower.endsWith(ext) && name.length > ext.length) return name.slice(0, -ext.length) + to;
  return `${name || 'data'}.out`;
}

/** What the save dialog offers for a decompressed file: its own extension, or any file. */
export function decompressedFilter(name: string): { name: string; extensions: string[] }[] {
  const ext = /\.([A-Za-z0-9]{1,10})$/.exec(name)?.[1];
  return ext ? [{ name: ext.toUpperCase(), extensions: [ext] }] : [];
}

/** A file to compress or decompress, and how. */
export interface FileJob {
  file: Blob;
  job: GzipJob;
}

/** Reads `input.file` and runs its job (the worker's work, and the inline run's), reporting progress. */
export async function runFileJob({ file, job }: FileJob, { progress }: WorkContext): Promise<JobResult> {
  let data: Uint8Array;
  try {
    data = new Uint8Array(await file.arrayBuffer());
  } catch {
    return { ok: false, error: { code: 'read' } };
  }
  return runJob(data, job, progress);
}
