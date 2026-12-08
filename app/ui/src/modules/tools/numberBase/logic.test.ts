import { describe, expect, it } from 'vitest';
import { bitLength, digitRange, fixedWidth, formatInBase, groupDigits, parseInteger, patternIn } from './logic';

const read = (text: string, base: number) => {
  const r = parseInteger(text, base);
  if (!r?.ok) throw new Error(`not read: ${text}`);
  return r;
};
const value = (text: string, base: number) => read(text, base).value;
const errorOf = (text: string, base: number) => {
  const r = parseInteger(text, base);
  if (!r || r.ok) throw new Error(`read: ${text}`);
  return r.error;
};

describe('reading a number', () => {
  it('reads each base, letters in either case', () => {
    expect(value('1010', 2)).toBe(10n);
    expect(value('755', 8)).toBe(493n);
    expect(value('-42', 10)).toBe(-42n);
    expect(value('deadBEEF', 16)).toBe(0xdeadbeefn);
    expect(value('zz', 36)).toBe(1295n);
    expect(value('+12', 3)).toBe(5n);
  });

  it('takes spaces, line breaks and _ between digits', () => {
    expect(value('1_000_000', 10)).toBe(1_000_000n);
    expect(value(' 1010 1100\n0001 ', 2)).toBe(0b101011000001n);
    expect(value('- 5', 10)).toBe(-5n);
  });

  it('lets a prefix decide the base, unless its letter is a digit of the base', () => {
    expect(read('0xFF', 10)).toEqual({ ok: true, value: 255n, base: 16, prefix: '0x' });
    expect(read('-0b101', 10)).toMatchObject({ value: -5n, base: 2, prefix: '0b' });
    expect(read('0o17', 16)).toMatchObject({ value: 15n, base: 8 });
    // In hex, 0b1 is the number B1.
    expect(read('0b1', 16)).toMatchObject({ value: 0xb1n, base: 16, prefix: null });
    expect(read('0x1', 36)).toMatchObject({ value: 36n * 33n + 1n, base: 36, prefix: null });
  });

  it('keeps any size exact', () => {
    const big = '123456789012345678901234567890123456789';
    expect(value(big, 10).toString()).toBe(big);
    const base36 = BigInt(big).toString(36);
    expect(value(base36, 36).toString()).toBe(big);
    expect(value(BigInt(big).toString(7), 7).toString()).toBe(big);
    expect(value('1'.repeat(200), 2)).toBe((1n << 200n) - 1n);
  });

  it('names the digit that is not one, and where it is', () => {
    expect(errorOf('1021', 2)).toEqual({ code: 'badDigit', index: 2, char: '2', base: 2 });
    expect(errorOf('12,5', 10)).toEqual({ code: 'badDigit', index: 2, char: ',', base: 10 });
    expect(errorOf('0xFG', 10)).toEqual({ code: 'badDigit', index: 3, char: 'G', base: 16 });
    expect(errorOf('-', 10)).toEqual({ code: 'noDigits' });
    expect(errorOf('0x', 10)).toEqual({ code: 'noDigits' });
    expect(parseInteger('  ', 10)).toBeNull();
  });

  it('lists the digits of a base', () => {
    expect(digitRange(2)).toBe('0–1');
    expect(digitRange(10)).toBe('0–9');
    expect(digitRange(11)).toBe('0–9, A');
    expect(digitRange(16)).toBe('0–9, A–F');
    expect(digitRange(36)).toBe('0–9, A–Z');
  });
});

describe('writing a number', () => {
  it('in any base, upper or lower case, grouped or not', () => {
    expect(formatInBase(255n, 16, { upper: true, group: false })).toBe('FF');
    expect(formatInBase(-255n, 16, { upper: false, group: false })).toBe('-ff');
    expect(formatInBase(1234567n, 10, { upper: false, group: true })).toBe('1 234 567');
    expect(formatInBase(0b1011010n, 2, { upper: false, group: true })).toBe('101 1010');
    expect(formatInBase(-0xdeadbeefn, 16, { upper: true, group: true })).toBe('-DEAD BEEF');
    expect(formatInBase(0n, 8, { upper: false, group: true })).toBe('0');
    expect(groupDigits('123', 3)).toBe('123');
  });

  it('counts the bits of the magnitude', () => {
    expect(bitLength(0n)).toBe(0);
    expect(bitLength(255n)).toBe(8);
    expect(bitLength(-256n)).toBe(9);
  });
});

describe('two’s complement', () => {
  it('writes a negative number in a fixed width', () => {
    const r = fixedWidth(-1n, 8);
    expect(r).toEqual({ ok: true, pattern: 255n, signed: -1n, unsigned: 255n });
    if (r.ok) expect(patternIn(r.pattern, 8, 2, { upper: false, group: true })).toBe('1111 1111');
    const s = fixedWidth(-2n, 32);
    if (s.ok) expect(patternIn(s.pattern, 32, 16, { upper: true, group: false })).toBe('FFFFFFFE');
    const t = fixedWidth(-(1n << 63n), 64);
    expect(t).toMatchObject({ ok: true, pattern: 1n << 63n });
  });

  it('reads a bit pattern back as signed and unsigned', () => {
    expect(fixedWidth(0xffffn, 16)).toEqual({ ok: true, pattern: 0xffffn, signed: -1n, unsigned: 0xffffn });
    expect(fixedWidth(5n, 8)).toEqual({ ok: true, pattern: 5n, signed: 5n, unsigned: 5n });
    const r = fixedWidth(5n, 16);
    if (r.ok) expect(patternIn(r.pattern, 16, 2, { upper: false, group: false })).toBe('0000000000000101');
  });

  it('says when a number does not fit', () => {
    expect(fixedWidth(-129n, 8)).toEqual({ ok: false, min: -128n, maxSigned: 127n, max: 255n });
    expect(fixedWidth(256n, 8)).toMatchObject({ ok: false });
    expect(fixedWidth(-128n, 8)).toMatchObject({ ok: true, pattern: 128n });
  });
});
