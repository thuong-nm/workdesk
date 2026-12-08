// Whole numbers in any base from 2 to 36, of any size (BigInt): reading one (with a sign, a 0b / 0o / 0x prefix and
// spaces or _ between digits), writing one (digits grouped or not), and its fixed-width two's complement.

export type ParseError =
  /** `index`: where `char` is in the text as given. */
  | { code: 'badDigit'; index: number; char: string; base: number }
  /** A sign or a prefix with no digits after it. */
  | { code: 'noDigits' };

export type ParseResult =
  /** `base`: the one the number was read in (a prefix can decide it); `prefix`: "0x"… when there was one. */
  | { ok: true; value: bigint; base: number; prefix: string | null }
  | { ok: false; error: ParseError };

const PREFIXES: Record<string, number> = { b: 2, o: 8, x: 16 };

const isSeparator = (c: string) => c === '_' || /\s/.test(c);

/** A digit's value (0–35, letters in either case), or -1. */
function digitValue(c: string): number {
  const code = c.charCodeAt(0);
  if (code >= 48 && code <= 57) return code - 48;
  const lower = code | 32;
  if (c.length === 1 && lower >= 97 && lower <= 122) return lower - 87;
  return -1;
}

/** The digits `base` uses, for messages: "0–1", "0–9", "0–9, A", "0–9, A–F". */
export function digitRange(base: number): string {
  if (base <= 10) return `0–${base - 1}`;
  const last = String.fromCharCode(54 + base);
  return base === 11 ? '0–9, A' : `0–9, A–${last}`;
}

/** Whole digits (lower case, valid in `base`) as a BigInt, a chunk at a time so a long number stays quick. */
function digitsToBigInt(digits: string, base: number): bigint {
  if (base === 10) return BigInt(digits);
  if (base === 16) return BigInt(`0x${digits}`);
  if (base === 8) return BigInt(`0o${digits}`);
  if (base === 2) return BigInt(`0b${digits}`);
  // The most digits whose value stays an exact double.
  const chunk = Math.floor(53 / Math.log2(base));
  let i = digits.length % chunk || chunk;
  let value = BigInt(parseInt(digits.slice(0, i), base));
  const scale = BigInt(base) ** BigInt(chunk);
  for (; i < digits.length; i += chunk) value = value * scale + BigInt(parseInt(digits.slice(i, i + chunk), base));
  return value;
}

/**
 * Reads a whole number written in `base` (2–36). Spaces, line breaks and `_` may separate digits; a leading `-` or
 * `+`, then `0b`, `0o` or `0x` (when that letter is not itself a digit of `base`) switch to base 2, 8 or 16.
 * `null` for a blank input.
 */
export function parseInteger(text: string, base: number): ParseResult | null {
  let i = 0;
  const skip = () => {
    while (i < text.length && isSeparator(text[i])) i++;
  };
  skip();
  if (i >= text.length) return null;
  let negative = false;
  if (text[i] === '-' || text[i] === '+') {
    negative = text[i] === '-';
    i++;
    skip();
  }
  let readBase = base;
  let prefix: string | null = null;
  const letter = (text[i + 1] ?? '').toLowerCase();
  if (text[i] === '0' && letter in PREFIXES && digitValue(letter) >= base) {
    readBase = PREFIXES[letter];
    prefix = text.slice(i, i + 2);
    i += 2;
  }
  let digits = '';
  for (; i < text.length; i++) {
    const c = text[i];
    if (isSeparator(c)) continue;
    const v = digitValue(c);
    if (v < 0 || v >= readBase) {
      const char = String.fromCodePoint(text.codePointAt(i)!);
      return { ok: false, error: { code: 'badDigit', index: i, char, base: readBase } };
    }
    digits += c.toLowerCase();
  }
  if (!digits) return { ok: false, error: { code: 'noDigits' } };
  const magnitude = digitsToBigInt(digits, readBase);
  return { ok: true, value: negative ? -magnitude : magnitude, base: readBase, prefix };
}

/** Digits grouped from the right: 4 for bases 2, 4 and 16, 3 for the others. */
export const groupSize = (base: number) => (base === 2 || base === 4 || base === 16 ? 4 : 3);

/** `digits` with a space every `size` digits, counted from the right. */
export function groupDigits(digits: string, size: number): string {
  const first = digits.length % size || size;
  const groups = [digits.slice(0, first)];
  for (let i = first; i < digits.length; i += size) groups.push(digits.slice(i, i + size));
  return groups.join(' ');
}

export interface WriteOptions {
  upper: boolean;
  group: boolean;
}

/** Writes `value` in `base`, with a leading minus when negative. */
export function formatInBase(value: bigint, base: number, { upper, group }: WriteOptions): string {
  const negative = value < 0n;
  let digits = (negative ? -value : value).toString(base);
  if (upper) digits = digits.toUpperCase();
  if (group) digits = groupDigits(digits, groupSize(base));
  return negative ? `-${digits}` : digits;
}

/** How many bits the magnitude needs (0 for zero). */
export const bitLength = (value: bigint): number => (value === 0n ? 0 : (value < 0n ? -value : value).toString(2).length);

export type FixedWidth =
  /** `pattern`: the `width` bits (two's complement when negative), read back as signed and unsigned. */
  | { ok: true; pattern: bigint; signed: bigint; unsigned: bigint }
  /** It needs more bits: a `width`-bit number holds `min` (signed) to `max` (unsigned). */
  | { ok: false; min: bigint; maxSigned: bigint; max: bigint };

/** `value` in `width` bits: a negative one in two's complement, a positive one up to the unsigned maximum. */
export function fixedWidth(value: bigint, width: number): FixedWidth {
  const size = 1n << BigInt(width);
  const half = size >> 1n;
  if (value < -half || value >= size) return { ok: false, min: -half, maxSigned: half - 1n, max: size - 1n };
  const pattern = value < 0n ? size + value : value;
  return { ok: true, pattern, signed: pattern >= half ? pattern - size : pattern, unsigned: pattern };
}

/** The bit pattern written out in full: `width` binary digits, or `width / 4` hex digits. */
export function patternIn(pattern: bigint, width: number, base: 2 | 16, options: WriteOptions): string {
  let digits = pattern.toString(base).padStart(base === 2 ? width : width / 4, '0');
  if (options.upper) digits = digits.toUpperCase();
  return options.group ? groupDigits(digits, 4) : digits;
}
