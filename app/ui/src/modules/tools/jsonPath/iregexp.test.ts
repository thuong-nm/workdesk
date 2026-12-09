import { describe, expect, it } from 'vitest';
import { compileIRegexp, translateIRegexp } from './iregexp';

const source = (pattern: string) => {
  const t = translateIRegexp(pattern);
  return t.ok ? t.source : null;
};

describe('I-Regexp → JavaScript', () => {
  it.each([
    ['abc', 'abc'],
    ['a.c', 'a[^\\n\\r]c'],
    ['(ab)+', '(?:ab)+'],
    ['a|b|', 'a|b|'],
    ['a{2}b{1,}c{0,3}', 'a{2}b{1,}c{0,3}'],
    ['[a-z0-9_]', '[a-z0-9_]'],
    ['[^.]', '[^.]'],
    ['[-a]', '[\\-a]'],
    ['[a-]', '[a\\-]'],
    ['[\\-\\]]', '[\\-\\]]'],
    ['a\\-b', 'a-b'],
    ['\\.\\*\\n\\t', '\\.\\*\\n\\t'],
    ['\\p{Lu}\\P{Nd}', '\\p{Lu}\\P{Nd}'],
    ['[\\p{L}_]', '[\\p{L}_]'],
    ['^ab$', '^ab$'],
    ['', ''],
  ])('%s → %s', (pattern, expected) => {
    expect(source(pattern)).toBe(expected);
  });

  it.each([
    ['[', 1],
    ['a]', 1],
    ['a)', 1],
    ['(a', 2],
    ['*a', 0],
    ['a{,3}', 1],
    ['[]', 1],
    ['[^]', 2],
    ['[a-b-c]', 4],
    ['[a[b]', 2],
    ['\\p{Foo}', 0],
    ['\\x41', 0],
    ['a{', 1],
  ])('refuses %s (at %i)', (pattern, at) => {
    expect(translateIRegexp(pattern)).toMatchObject({ ok: false, at });
  });

  it('says what other flavours’ features to write instead', () => {
    expect(translateIRegexp('a\\d')).toEqual({ ok: false, at: 1, hint: { kind: 'shorthand', text: '\\d', fix: '[0-9]' } });
    expect(translateIRegexp('\\bword')).toMatchObject({ hint: { kind: 'boundary', text: '\\b' } });
    expect(translateIRegexp('(?:a)')).toMatchObject({ hint: { kind: 'group' } });
    expect(translateIRegexp('(?i)a')).toMatchObject({ hint: { kind: 'group' } });
    expect(translateIRegexp('(a)\\1')).toMatchObject({ hint: { kind: 'backref', text: '\\1' } });
    expect(translateIRegexp('a*?')).toMatchObject({ hint: { kind: 'lazy' } });
  });
});

describe('compiled', () => {
  it('match() covers the whole string, search() any part', () => {
    expect(compileIRegexp('b', true)!.test('abc')).toBe(false);
    expect(compileIRegexp('b', false)!.test('abc')).toBe(true);
    expect(compileIRegexp('a|bc', true)!.test('bc')).toBe(true);
    expect(compileIRegexp('a|bc', true)!.test('abc')).toBe(false);
  });

  it('. is any character but \\n and \\r, a whole code point', () => {
    const dot = compileIRegexp('.', true)!;
    expect(['\u2028', '\u2029', '\u{1F600}', 'x'].map((s) => dot.test(s))).toEqual([true, true, true, true]);
    expect(['\n', '\r', ''].map((s) => dot.test(s))).toEqual([false, false, false]);
  });

  it('is null for a pattern that isn’t valid, even when the grammar allows it', () => {
    expect(compileIRegexp('[', true)).toBeNull();
    expect(compileIRegexp('a{3,1}', true)).toBeNull();
    expect(compileIRegexp('[z-a]', false)).toBeNull();
  });
});
