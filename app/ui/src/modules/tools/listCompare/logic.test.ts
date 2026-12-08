import { describe, expect, it } from 'vitest';
import { compareLists, parseList, sortItems, type ListOptions } from './logic';

const EXACT: ListOptions = { ignoreCase: false, trim: false, ignoreEmpty: false };
const LOOSE: ListOptions = { ignoreCase: true, trim: true, ignoreEmpty: true };

describe('reading a list', () => {
  it('counts items with repeats, keeps the first spelling of each', () => {
    const list = parseList('Apple\napple\r\n  banana \n\n   \nApple', LOOSE);
    expect(list.total).toBe(4);
    expect([...list.items.values()]).toEqual(['Apple', 'banana']);
  });

  it('keeps empty lines and spaces when asked to', () => {
    const list = parseList('a\n\n a', EXACT);
    expect(list.total).toBe(3);
    expect([...list.items.values()]).toEqual(['a', '', ' a']);
    expect(parseList('', EXACT).total).toBe(0);
  });

  it('treats the two Unicode forms of an accented letter as one item', () => {
    const list = parseList('Hu\u00e9\nHue\u0301', EXACT);
    expect(list.items.size).toBe(1);
  });
});

describe('comparing two lists', () => {
  it('gives both, only A, only B and either, without repeats', () => {
    const r = compareLists('a\nb\nc\nb', 'c\nd\na\nd', EXACT);
    expect(r.both).toEqual(['a', 'c']);
    expect(r.onlyA).toEqual(['b']);
    expect(r.onlyB).toEqual(['d']);
    expect(r.either).toEqual(['a', 'b', 'c', 'd']);
    expect([r.a.total, r.b.total]).toEqual([4, 4]);
  });

  it('ignores case and spaces when asked to, showing items as A writes them', () => {
    const r = compareLists('Hà Nội\n Huế', 'hà nội\nHUẾ  \nĐà Nẵng', LOOSE);
    expect(r.both).toEqual(['Hà Nội', 'Huế']);
    expect(r.onlyB).toEqual(['Đà Nẵng']);
    expect(compareLists('A', 'a', EXACT).both).toEqual([]);
    expect(compareLists('a ', 'a', EXACT).both).toEqual([]);
  });

  it('handles empty lists', () => {
    const r = compareLists('', 'x', LOOSE);
    expect(r.both).toEqual([]);
    expect(r.onlyB).toEqual(['x']);
    expect(r.either).toEqual(['x']);
  });
});

describe('sorting', () => {
  it('sorts A→Z with numbers by value, accents next to their letter', () => {
    expect(sortItems(['item 10', 'item 2', 'Bình', 'an', 'Ánh'], 'vi')).toEqual(['an', 'Ánh', 'Bình', 'item 2', 'item 10']);
  });
});
