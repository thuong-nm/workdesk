import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { COLUMN_LIMITS_KEY, DEFAULT_COLUMN_LIMIT, limitOf, parseColumnLimit, readColumnLimits, storeColumnLimit } from './columnLimits';

describe('"Tasks shown" input', () => {
  it('takes a whole number from 1 to 500', () => {
    expect(parseColumnLimit('1')).toBe(1);
    expect(parseColumnLimit(' 35 ')).toBe(35);
    expect(parseColumnLimit('500')).toBe(500);
  });
  it('refuses anything else', () => {
    for (const bad of ['', ' ', '0', '501', '-3', '2.5', '1e2', 'abc', '20 cards']) expect(parseColumnLimit(bad)).toBeNull();
  });
});

describe('column limits (localStorage)', () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => vi.restoreAllMocks());

  it('a column without a saved limit draws 20', () => {
    expect(DEFAULT_COLUMN_LIMIT).toBe(20);
    expect(readColumnLimits()).toEqual({});
    expect(limitOf(readColumnLimits(), 'c1')).toBe(20);
  });

  it('keeps each column’s limit in one JSON map; the default is not stored', () => {
    expect(storeColumnLimit('c1', 5)).toEqual({ c1: 5 });
    expect(storeColumnLimit('c2', 120)).toEqual({ c1: 5, c2: 120 });
    expect(JSON.parse(localStorage.getItem(COLUMN_LIMITS_KEY) ?? '')).toEqual({ c1: 5, c2: 120 });
    expect(storeColumnLimit('c1', 20)).toEqual({ c2: 120 });
    expect(readColumnLimits()).toEqual({ c2: 120 });
  });

  it('a broken map or entry means the default', () => {
    localStorage.setItem(COLUMN_LIMITS_KEY, '{not json');
    expect(readColumnLimits()).toEqual({});
    localStorage.setItem(COLUMN_LIMITS_KEY, '[5]');
    expect(readColumnLimits()).toEqual({});
    localStorage.setItem(COLUMN_LIMITS_KEY, JSON.stringify({ c1: 0, c2: 501, c3: 2.5, c4: '7', c5: 7 }));
    const limits = readColumnLimits();
    expect(limits).toEqual({ c5: 7 });
    expect(['c1', 'c2', 'c3', 'c4'].map((c) => limitOf(limits, c))).toEqual([20, 20, 20, 20]);
  });

  it('works without storage (blocked or full): the default, and no crash on save', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('full');
    });
    expect(readColumnLimits()).toEqual({});
    expect(storeColumnLimit('c1', 5)).toEqual({ c1: 5 });
  });
});
