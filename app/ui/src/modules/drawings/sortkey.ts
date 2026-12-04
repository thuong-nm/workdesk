// Fractional sort keys, as `crates/core/src/sortkey.rs` makes them (D8): base-62 fractions (`0-9A-Za-z`, ASCII order)
// without a trailing `0`. A drawing's elements are stacked by them, so bringing one to the front rewrites that element
// only. Core checks every key it receives with the same rule.

const DIGITS = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';
const BASE = 62;

const digit = (c: string | undefined) => (c === undefined ? -1 : DIGITS.indexOf(c));

export function isValidKey(key: string): boolean {
  return key.length > 0 && [...key].every((c) => digit(c) >= 0) && !key.endsWith('0');
}

function midpoint(a: string, b: string | null): string {
  if (b !== null) {
    // Skip the common prefix (`a` is padded with zeros).
    let n = 0;
    while (n < b.length && (a[n] ?? '0') === b[n]) n++;
    if (n > 0) return b.slice(0, n) + midpoint(n <= a.length ? a.slice(n) : '', b.slice(n));
  }
  const da = a.length > 0 ? digit(a[0]) : 0;
  const db = b !== null && b.length > 0 ? digit(b[0]) : BASE;
  if (db - da > 1) return DIGITS[Math.ceil((da + db) / 2)];
  if (b !== null && b.length > 1) return b.slice(0, 1);
  return DIGITS[da] + midpoint(a.length > 0 ? a.slice(1) : a, null);
}

/** A key strictly between `before` and `after` (`null` = open end). Throws on keys out of order. */
export function between(before: string | null, after: string | null): string {
  const a = before ?? '';
  if (after !== null && a >= after) throw new Error(`sort keys out of order: ${a} >= ${after}`);
  return midpoint(a, after);
}

/** `n` keys after `last` (or from the start), each above the previous one. */
export function keysAfter(last: string | null, n: number): string[] {
  const out: string[] = [];
  let prev = last;
  for (let i = 0; i < n; i++) {
    prev = between(prev, null);
    out.push(prev);
  }
  return out;
}

/** `n` keys before `first`, in ascending order (all below it). */
export function keysBefore(first: string | null, n: number): string[] {
  const out: string[] = [];
  let next = first;
  for (let i = 0; i < n; i++) {
    next = between(null, next);
    out.unshift(next);
  }
  return out;
}
