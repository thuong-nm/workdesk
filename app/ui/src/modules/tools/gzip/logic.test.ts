import { describe, expect, it } from 'vitest';
import { base64ToBytes, bytesToBase64, utf8Decode, utf8Encode } from '../lib/bytes';
import {
  adler32Update,
  compress,
  compressedName,
  compressText,
  decompress,
  decompressedFilter,
  decompressedName,
  decompressText,
  detect,
  parseGzipHeader,
  runJob,
  type Format,
  type JobResult,
} from './logic';

const b64 = (text: string) => {
  const r = base64ToBytes(text);
  if (!r.ok) throw new Error('bad test base64');
  return r.bytes;
};
const ok = (r: JobResult) => {
  if (!r.ok) throw new Error(`expected success, got ${JSON.stringify(r.error)}`);
  return r;
};
const errorOf = (r: JobResult) => (r.ok ? null : r.error);
// Byte by byte: fflate's arrays and TextEncoder's come from different realms under jsdom, which toEqual tells apart.
const same = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, i) => v === b[i]);
const join = (...parts: Uint8Array[]) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
};

const TEXT = utf8Encode('Xin chào, Workdesk! 你好. '.repeat(400));
// Made by other implementations: Python's gzip / zlib modules and GNU gzip.
const PY_GZIP_HELLO = 'H4sIAAAAAAACA8tIzcnJBwCGphA2BQAAAA==';
const ZLIB_HELLO = 'eJzLSM3JyQcABiwCFQ==';
const RAW_HELLO = 'y0jNyckHAA==';
/** `gzip -c tệp.txt`, the file holding "Xin chào, Workdesk!\n", modified 2026-12-01 10:00 UTC. */
const GNU_GZIP_FILE = 'H4sICKCaDmsAA3Thu4dwLnR4dACLyMxTSM44vCBfRyE8vyg7JbU4W5ELABj7wIEVAAAA';

describe('compress and decompress', () => {
  it.each<Format>(['gzip', 'zlib', 'deflate'])('round-trips %s at levels 1, 6 and 9', (format) => {
    for (const level of [1, 6, 9]) {
      const packed = ok(compress(TEXT, { format, level }));
      expect(packed.bytes.length).toBeLessThan(TEXT.length / 10);
      expect(same(ok(decompress(packed.bytes, format)).bytes, TEXT)).toBe(true);
    }
  });

  it('round-trips empty data and data bigger than a chunk, reporting progress', () => {
    expect(ok(decompress(ok(compress(new Uint8Array(0), { format: 'gzip', level: 6 })).bytes, 'gzip')).bytes.length).toBe(0);
    const big = new Uint8Array(3_000_000).map((_, i) => (i * 31 + (i >> 9)) & 255);
    const progress: number[] = [];
    const packed = ok(compress(big, { format: 'gzip', level: 1 }, (f) => progress.push(f)));
    expect(progress).toEqual([1_048_576 / 3_000_000, 2_097_152 / 3_000_000, 1]);
    expect(same(ok(decompress(packed.bytes, 'gzip')).bytes, big)).toBe(true);
  });

  it('reads what other tools wrote', () => {
    expect(utf8Decode(ok(decompress(b64(PY_GZIP_HELLO), 'gzip')).bytes)).toBe('hello');
    expect(utf8Decode(ok(decompress(b64(ZLIB_HELLO), 'zlib')).bytes)).toBe('hello');
    expect(utf8Decode(ok(decompress(b64(RAW_HELLO), 'deflate')).bytes)).toBe('hello');
    const gnu = ok(decompress(b64(GNU_GZIP_FILE), 'gzip'));
    expect(utf8Decode(gnu.bytes)).toBe('Xin chào, Workdesk!\n');
    expect(gnu.header).toEqual({ name: 'tệp.txt', comment: null, mtime: 1796119200, length: 20 });
  });

  it('keeps the file name (as UTF-8) and time in the gzip header, and leaves them out for text', () => {
    const packed = ok(compress(TEXT, { format: 'gzip', level: 6, filename: 'Báo cáo.txt', mtime: 1796119200_000 }));
    const header = parseGzipHeader(packed.bytes);
    expect(header).toEqual({ ok: true, header: { name: 'Báo cáo.txt', comment: null, mtime: 1796119200, length: 10 + utf8Encode('Báo cáo.txt').length + 1 } });
    const plain = ok(compress(TEXT, { format: 'gzip', level: 6 }));
    expect(parseGzipHeader(plain.bytes)).toEqual({ ok: true, header: { name: null, comment: null, mtime: 0, length: 10 } });
  });

  it('compresses better at level 9 than at level 1', () => {
    const data = utf8Encode(Array.from({ length: 5000 }, (_, i) => `row ${i % 97} value ${(i * 7919) % 1000}`).join('\n'));
    expect(ok(compress(data, { format: 'gzip', level: 9 })).bytes.length).toBeLessThan(ok(compress(data, { format: 'gzip', level: 1 })).bytes.length);
  });

  it('stops when the result grows past the limit', () => {
    const zeros = ok(compress(new Uint8Array(1_000_000), { format: 'gzip', level: 6 })).bytes;
    expect(errorOf(decompress(zeros, 'gzip', undefined, 500_000))).toEqual({ code: 'tooBig', limit: 500_000, input: false });
    expect(errorOf(compress(TEXT, { format: 'gzip', level: 6 }, undefined, 20))).toEqual({ code: 'tooBig', limit: 20, input: false });
  });

  it('runs a job either way', () => {
    const packed = ok(runJob(TEXT, { op: 'compress', format: 'zlib', level: 6 }));
    expect(same(ok(runJob(packed.bytes, { op: 'decompress', format: 'zlib' })).bytes, TEXT)).toBe(true);
  });
});

describe('gzip members and what follows them', () => {
  const one = ok(compress(utf8Encode('first '), { format: 'gzip', level: 6 })).bytes;
  const two = ok(compress(utf8Encode('second'), { format: 'gzip', level: 6 })).bytes;

  it('joins members written one after the other (cat a.gz b.gz)', () => {
    const r = ok(decompress(join(one, two), 'gzip'));
    expect(utf8Decode(r.bytes)).toBe('first second');
    expect(r.members).toBe(2);
  });

  it('ignores bytes after the end, and says how many', () => {
    expect(ok(decompress(join(one, new Uint8Array(2)), 'gzip')).trailing).toBe(2);
    const r = ok(decompress(join(one, new Uint8Array(512)), 'gzip'));
    expect(utf8Decode(r.bytes)).toBe('first ');
    expect(r.trailing).toBe(512);
  });

  it('checks every member against its own trailer', () => {
    const bad = join(one, two);
    bad[one.length - 6] ^= 1;
    expect(errorOf(decompress(bad, 'gzip'))).toEqual({ code: 'checksum' });
  });
});

describe('damaged data', () => {
  const packed = ok(compress(TEXT, { format: 'gzip', level: 6, filename: 'notes.txt' })).bytes;

  it('says a gzip cut short is truncated, wherever the cut is', () => {
    for (const cut of [1, 5, 15, 40, packed.length - 8, packed.length - 5, packed.length - 1]) {
      expect(errorOf(decompress(packed.subarray(0, cut), 'gzip'))).toEqual({ code: 'truncated' });
    }
  });

  it('says a broken stream is corrupt and a wrong checksum is one', () => {
    const broken = packed.slice();
    broken[60] ^= 0xff;
    expect(['corrupt', 'checksum']).toContain(errorOf(decompress(broken, 'gzip'))?.code);
    const crc = packed.slice();
    crc[packed.length - 7] ^= 1;
    expect(errorOf(decompress(crc, 'gzip'))).toEqual({ code: 'checksum' });
    const header = packed.slice();
    header[3] = 0x80;
    expect(errorOf(decompress(header, 'gzip'))).toEqual({ code: 'corrupt' });
  });

  it('checks zlib data: cut, wrong checksum, preset dictionary', () => {
    const z = ok(compress(TEXT, { format: 'zlib', level: 6 })).bytes;
    expect(errorOf(decompress(z.subarray(0, z.length - 2), 'zlib'))).toEqual({ code: 'truncated' });
    expect(errorOf(decompress(z.subarray(0, 3), 'zlib'))).toEqual({ code: 'truncated' });
    expect(errorOf(decompress(z.subarray(0, 1), 'zlib'))).toEqual({ code: 'truncated' });
    const sum = z.slice();
    sum[z.length - 1] ^= 1;
    expect(errorOf(decompress(sum, 'zlib'))).toEqual({ code: 'checksum' });
    expect(errorOf(decompress(new Uint8Array([0x78, 0xbb, 0, 0, 0, 0]), 'zlib'))).toEqual({ code: 'dictionary' });
  });

  it('says raw deflate cut short is truncated', () => {
    const raw = ok(compress(TEXT, { format: 'deflate', level: 6 })).bytes;
    expect(errorOf(decompress(raw.subarray(0, raw.length >> 1), 'deflate'))).toEqual({ code: 'truncated' });
  });

  it('says an empty input is empty', () => {
    expect(errorOf(decompress(new Uint8Array(0), 'gzip'))).toEqual({ code: 'empty' });
  });
});

describe('the wrong format', () => {
  const gz = ok(compress(TEXT, { format: 'gzip', level: 6 })).bytes;
  const z = ok(compress(TEXT, { format: 'zlib', level: 6 })).bytes;
  const raw = ok(compress(TEXT, { format: 'deflate', level: 6 })).bytes;

  it('names the format the data is in', () => {
    expect(errorOf(decompress(z, 'gzip'))).toMatchObject({ code: 'wrongFormat', found: 'zlib', start: expect.stringMatching(/^78 9c [0-9a-f]{2} [0-9a-f]{2}$/) });
    expect(errorOf(decompress(raw, 'gzip'))).toMatchObject({ code: 'wrongFormat', found: 'deflate' });
    expect(errorOf(decompress(gz, 'zlib'))).toMatchObject({ code: 'wrongFormat', found: 'gzip' });
    expect(errorOf(decompress(gz, 'deflate'))).toMatchObject({ code: 'wrongFormat', found: 'gzip' });
    expect(errorOf(decompress(z, 'deflate'))).toMatchObject({ code: 'wrongFormat', found: 'zlib' });
    expect(errorOf(decompress(utf8Encode('Hello, this is plain text.\n'), 'deflate'))).toMatchObject({ code: 'wrongFormat', found: 'text' });
  });

  it('recognises other archives, base64 text, plain text and the unknown', () => {
    expect(detect(new Uint8Array([0x50, 0x4b, 3, 4, 20, 0]))).toBe('zip');
    expect(detect(utf8Encode('BZh91AY&SY'))).toBe('bzip2');
    expect(detect(new Uint8Array([0xfd, 0x37, 0x7a, 0x58, 0x5a, 0, 0]))).toBe('xz');
    expect(detect(new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 0]))).toBe('zstd');
    expect(detect(new Uint8Array([0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]))).toBe('7z');
    expect(detect(utf8Encode(bytesToBase64(gz)))).toBe('base64');
    expect(detect(utf8Encode(`${bytesToBase64(z)}\n`))).toBe('base64');
    expect(detect(utf8Encode('Xin chào\tthế giới\r\n'))).toBe('text');
    expect(detect(new Uint8Array([0xff, 0xff, 0xff, 0xff, 0x00, 0x01]))).toBe('unknown');
    expect(errorOf(decompress(new Uint8Array([0xff, 0xfe, 0x00, 0x01, 0x02]), 'gzip'))).toEqual({ code: 'wrongFormat', found: 'unknown', start: 'ff fe 00 01' });
  });
});

describe('text mode', () => {
  it('compresses UTF-8 text to base64 and back', () => {
    const packed = compressText('Xin chào, Workdesk! 你好', 'gzip', 6);
    if (!packed.ok) throw new Error('compress failed');
    expect(packed.output.startsWith('H4sI')).toBe(true);
    const back = decompressText(packed.output, 'gzip');
    expect(back).toMatchObject({ ok: true, output: 'Xin chào, Workdesk! 你好', binary: false });
  });

  it('reads the base64 the way the Base64 Text tool does, and says where it breaks', () => {
    expect(decompressText(`${ZLIB_HELLO.slice(0, 8)}\n${ZLIB_HELLO.slice(8)}`, 'zlib')).toMatchObject({ ok: true, output: 'hello' });
    expect(decompressText('H4sI!AAA', 'gzip')).toEqual({ ok: false, error: { code: 'badChar', index: 4, char: '!' } });
    expect(decompressText('H4sIA', 'gzip')).toEqual({ ok: false, error: { code: 'badLength' } });
  });

  it('flags a result that is not text, and keeps its bytes', () => {
    const binary = new Uint8Array([0, 159, 146, 150, 255]);
    const r = decompressText(bytesToBase64(ok(compress(binary, { format: 'gzip', level: 6 })).bytes), 'gzip');
    expect(r).toMatchObject({ ok: true, output: '', binary: true });
    expect(r.ok && same(r.bytes, binary)).toBe(true);
  });
});

describe('file names', () => {
  it('adds the format extension', () => {
    expect(compressedName('notes.txt', 'gzip')).toBe('notes.txt.gz');
    expect(compressedName('notes.txt', 'zlib')).toBe('notes.txt.zz');
    expect(compressedName('notes.txt', 'deflate')).toBe('notes.txt.deflate');
  });

  it('prefers the name kept in the header, without folders', () => {
    const header = { name: 'C:\\exports\\report.csv', comment: null, mtime: 0, length: 0 };
    expect(decompressedName('download.gz', 'gzip', header)).toBe('report.csv');
  });

  it('otherwise drops the extension, or adds .out', () => {
    expect(decompressedName('logs.TXT.GZ', 'gzip', null)).toBe('logs.TXT');
    expect(decompressedName('site.tgz', 'gzip', null)).toBe('site.tar');
    expect(decompressedName('icon.svgz', 'gzip', null)).toBe('icon.svg');
    expect(decompressedName('data.zz', 'zlib', null)).toBe('data');
    expect(decompressedName('blob.bin', 'deflate', null)).toBe('blob.bin.out');
    expect(decompressedName('.gz', 'gzip', null)).toBe('.gz.out');
  });

  it('offers the file’s own extension in the save dialog', () => {
    expect(decompressedFilter('report.csv')).toEqual([{ name: 'CSV', extensions: ['csv'] }]);
    expect(decompressedFilter('README')).toEqual([]);
  });
});

describe('adler32', () => {
  it('gives the reference value', () => {
    expect(adler32Update(1, utf8Encode('Wikipedia')).toString(16)).toBe('11e60398');
  });

  it('stays exact over long runs of 0xff', () => {
    // 1 + 255·n for a, and the sum of those for b, reduced mod 65521.
    const n = 100_000;
    const a = (1 + 255 * n) % 65521;
    const b = (n + (255 * n * (n + 1)) / 2) % 65521;
    expect(adler32Update(1, new Uint8Array(n).fill(255))).toBe(((b << 16) | a) >>> 0);
  });
});
