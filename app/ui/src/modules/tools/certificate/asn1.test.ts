import { describe, expect, it } from 'vitest';
import {
  bigIntOf,
  booleanOf,
  children,
  DerError,
  integerBytes,
  MAX_DEPTH,
  oidOf,
  readElement,
  stringOf,
  timeOf,
  type DerProblem,
} from './asn1';

const der = (...bytes: number[]) => Uint8Array.from(bytes);
const ascii = (s: string) => Array.from(s, (c) => c.charCodeAt(0));
const read = (bytes: Uint8Array) => readElement(bytes, 0, bytes.length);

/** The problem `run` throws (it must throw a DerError). */
function problem(run: () => unknown): DerProblem {
  try {
    run();
  } catch (e) {
    if (e instanceof DerError) return e.problem;
    throw e;
  }
  throw new Error('no DerError');
}

describe('reading DER elements', () => {
  it('reads tags of every class, high tag numbers included', () => {
    expect(read(der(0x30, 0x00))).toMatchObject({ cls: 'universal', constructed: true, tag: 16, content: 2, end: 2 });
    expect(read(der(0xa3, 0x00))).toMatchObject({ cls: 'context', constructed: true, tag: 3 });
    expect(read(der(0x9f, 0x1f, 0x01, 0x00))).toMatchObject({ cls: 'context', constructed: false, tag: 31, content: 3, end: 4 });
    expect(read(der(0x5f, 0x81, 0x00, 0x00))).toMatchObject({ cls: 'application', tag: 128 });
    // A high tag number with a needless leading 0x80, or one that fits the short form.
    expect(problem(() => read(der(0x9f, 0x80, 0x1f, 0x00)))).toEqual({ code: 'badTag', at: 0 });
    expect(problem(() => read(der(0x9f, 0x05, 0x00)))).toEqual({ code: 'badTag', at: 0 });
  });

  it('takes definite lengths only, in as few bytes as they need', () => {
    expect(read(der(0x04, 0x81, 0x80, ...new Array(128).fill(0)))).toMatchObject({ content: 3, end: 131 });
    expect(problem(() => read(der(0x30, 0x80, 0x00, 0x00)))).toEqual({ code: 'indefinite', at: 1 });
    expect(problem(() => read(der(0x04, 0x81, 0x05, 1, 2, 3, 4, 5)))).toEqual({ code: 'longLength', at: 1 });
    expect(problem(() => read(der(0x04, 0x82, 0x00, 0x80, ...new Array(128).fill(0))))).toEqual({ code: 'longLength', at: 1 });
    expect(problem(() => read(der(0x04, 0x85, 1, 0, 0, 0, 0)))).toEqual({ code: 'hugeLength', at: 1 });
  });

  it('never reads past the end, and says how much was missing', () => {
    expect(problem(() => read(der(0x30, 0x82, 0x01, 0x00, 0x02)))).toEqual({ code: 'truncated', at: 0, need: 260, have: 5 });
    expect(problem(() => read(der(0x30)))).toEqual({ code: 'truncated', at: 0, need: null, have: 1 });
    expect(problem(() => read(der(0x30, 0x82, 0x01)))).toEqual({ code: 'truncated', at: 0, need: null, have: 3 });
    // An OCTET STRING of 5 bytes inside a SEQUENCE of 3.
    const outer = read(der(0x30, 0x03, 0x04, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00));
    expect(problem(() => children(outer))).toEqual({ code: 'overrun', at: 2, need: 7, have: 3 });
  });

  it('stops at a nesting depth no certificate reaches', () => {
    const levels = MAX_DEPTH + 5;
    const bytes: number[] = [];
    for (let i = 0; i < levels; i++) bytes.push(0x30, 2 * (levels - i - 1));
    let d = read(Uint8Array.from(bytes));
    expect(
      problem(() => {
        for (;;) d = children(d)[0];
      }),
    ).toEqual({ code: 'tooDeep', at: 2 * (MAX_DEPTH + 1) });
  });
});

describe('reading values', () => {
  it('reads INTEGERs as two’s complement and refuses padded ones', () => {
    expect(bigIntOf(integerBytes(read(der(0x02, 0x02, 0x00, 0x80))))).toBe(128n);
    expect(bigIntOf(integerBytes(read(der(0x02, 0x01, 0xff))))).toBe(-1n);
    expect(problem(() => integerBytes(read(der(0x02, 0x02, 0x00, 0x7f))))).toEqual({ code: 'badValue', at: 0, type: 'INTEGER' });
    expect(problem(() => integerBytes(read(der(0x02, 0x02, 0xff, 0x80))))).toEqual({ code: 'badValue', at: 0, type: 'INTEGER' });
    expect(problem(() => integerBytes(read(der(0x02, 0x00))))).toEqual({ code: 'badValue', at: 0, type: 'INTEGER' });
  });

  it('reads OIDs, with arcs of any size, and refuses malformed ones', () => {
    expect(oidOf(read(der(0x06, 0x03, 0x55, 0x04, 0x03)))).toBe('2.5.4.3');
    expect(oidOf(read(der(0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b)))).toBe('1.2.840.113549.1.1.11');
    expect(oidOf(read(der(0x06, 0x01, 0x27)))).toBe('0.39');
    // 2.25.<a 128-bit UUID>, as RFC 4122 allows: arcs bigger than any Number.
    const uuid = 0xf81d4fae7dec11d0a76500a0c91e6bf6n;
    const arc: number[] = [];
    for (let v = uuid; v > 0n; v >>= 7n) arc.unshift(Number(v & 0x7fn) | (arc.length ? 0x80 : 0));
    expect(oidOf(read(der(0x06, arc.length + 1, 0x69, ...arc)))).toBe(`2.25.${uuid}`);
    expect(problem(() => oidOf(read(der(0x06, 0x02, 0x80, 0x01))))).toEqual({ code: 'badValue', at: 0, type: 'OBJECT IDENTIFIER' });
    expect(problem(() => oidOf(read(der(0x06, 0x02, 0x55, 0x84))))).toEqual({ code: 'badValue', at: 0, type: 'OBJECT IDENTIFIER' });
    expect(problem(() => oidOf(read(der(0x06, 0x00))))).toMatchObject({ code: 'badValue' });
  });

  it('reads BOOLEANs of one byte', () => {
    expect(booleanOf(read(der(0x01, 0x01, 0xff)))).toBe(true);
    expect(booleanOf(read(der(0x01, 0x01, 0x00)))).toBe(false);
    expect(problem(() => booleanOf(read(der(0x01, 0x02, 0xff, 0xff))))).toMatchObject({ code: 'badValue', type: 'BOOLEAN' });
  });

  it('reads UTCTime with the RFC 5280 century rule, and GeneralizedTime with fractions', () => {
    const utc = (s: string) => timeOf(read(der(0x17, s.length, ...ascii(s)))).toISOString();
    const gen = (s: string) => timeOf(read(der(0x18, s.length, ...ascii(s)))).toISOString();
    expect(utc('491231235959Z')).toBe('2049-12-31T23:59:59.000Z');
    expect(utc('500101000000Z')).toBe('1950-01-01T00:00:00.000Z');
    expect(utc('000229120000Z')).toBe('2000-02-29T12:00:00.000Z');
    expect(gen('20550301120000Z')).toBe('2055-03-01T12:00:00.000Z');
    expect(gen('20550301120000.5Z')).toBe('2055-03-01T12:00:00.500Z');
    expect(gen('00010101000000Z')).toBe('0001-01-01T00:00:00.000Z');
    for (const bad of ['4912312359Z', '491231235959', '491231235959+0700', '010229000000Z', '491331000000Z', '491231240000Z']) {
      expect(problem(() => utc(bad)), bad).toEqual({ code: 'badTime', at: 0, text: bad });
    }
    for (const bad of ['20550301120000.50Z', '20550301120000.Z', '205503011200Z', '20550301120000']) {
      expect(problem(() => gen(bad)), bad).toEqual({ code: 'badTime', at: 0, text: bad });
    }
  });

  it('reads every string type in its own encoding', () => {
    const str = (tag: number, ...bytes: number[]) => stringOf(read(der(tag, bytes.length, ...bytes)));
    expect(str(0x0c, 0x4e, 0x67, 0x75, 0x79, 0xe1, 0xbb, 0x85, 0x6e)).toBe('Nguyễn');
    expect(str(0x1e, 0x00, 0x41, 0x00, 0xc4, 0x8b, 0xc1)).toBe('AÄ证');
    expect(str(0x1c, 0x00, 0x00, 0x00, 0x41, 0x00, 0x01, 0xf6, 0x00)).toBe('A\u{1f600}');
    expect(str(0x14, 0x41, 0xe9)).toBe('Aé');
    expect(str(0x13, ...ascii('VN'))).toBe('VN');
    // UTF-8 in a PrintableString (a mistake some CAs make) is read as UTF-8.
    expect(str(0x13, 0x48, 0xc3, 0xa0)).toBe('Hà');
    expect(problem(() => str(0x1e, 0x00, 0x41, 0x00))).toEqual({ code: 'badValue', at: 0, type: 'BMPString' });
    expect(problem(() => str(0x1c, 0x00, 0x11, 0x00, 0x00))).toEqual({ code: 'badValue', at: 0, type: 'UniversalString' });
    expect(problem(() => str(0x0c, 0xff))).toEqual({ code: 'badValue', at: 0, type: 'UTF8String' });
  });
});
