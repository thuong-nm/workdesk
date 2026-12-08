import { describe, expect, it } from 'vitest';
import { formatJson, parseJson } from './logic';

const pretty = (text: string, indent: '2' | '4' | 'tab' | null = '2', sortKeys = false) => {
  const r = formatJson(text, { indent, sortKeys });
  if (!r.ok) throw new Error(`${r.error.code} at ${r.error.line}:${r.error.column}`);
  return r.text;
};
const errorOf = (text: string) => {
  const r = parseJson(text);
  if (r.ok) throw new Error('parsed');
  return r.error;
};

describe('formatting JSON', () => {
  it('indents with spaces or a tab, and minifies', () => {
    expect(pretty('{"a":[1,2],"b":{}}')).toBe('{\n  "a": [\n    1,\n    2\n  ],\n  "b": {}\n}');
    expect(pretty('[ 1 , [] ]', '4')).toBe('[\n    1,\n    []\n]');
    expect(pretty('{"a":1}', 'tab')).toBe('{\n\t"a": 1\n}');
    expect(pretty(' {\n "a" : [ 1, 2 ] } ', null)).toBe('{"a":[1,2]}');
  });

  it('keeps numbers, strings and keys exactly as written', () => {
    expect(pretty('[12345678901234567890, 1.50, -0, 1E+5]', null)).toBe('[12345678901234567890,1.50,-0,1E+5]');
    expect(pretty('"caf\\u00e9 \\"x\\" \\/"', null)).toBe('"caf\\u00e9 \\"x\\" \\/"');
    expect(pretty('{"b":1,"a":2,"b":3}', null)).toBe('{"b":1,"a":2,"b":3}');
  });

  it('sorts keys at every level when asked, by their decoded text', () => {
    expect(pretty('{"b":{"y":1,"x":2},"a":[{"d":1,"c":2}],"\\u0041":0}', null, true)).toBe(
      '{"\\u0041":0,"a":[{"c":2,"d":1}],"b":{"x":2,"y":1}}',
    );
  });

  it('gives an empty output for an empty input', () => {
    expect(formatJson('  \n', { indent: '2', sortKeys: false })).toEqual({ ok: true, text: '' });
  });
});

describe('what is not JSON', () => {
  it('says where, and why', () => {
    expect(errorOf('{"a":1,}')).toMatchObject({ code: 'trailingComma', line: 1, column: 8 });
    expect(errorOf('[1,2,]')).toMatchObject({ code: 'trailingComma', column: 6 });
    expect(errorOf("{'a':1}")).toMatchObject({ code: 'singleQuotes', column: 2 });
    expect(errorOf('{a:1}')).toMatchObject({ code: 'expectedKey', found: 'a' });
    expect(errorOf('{"a" 1}')).toMatchObject({ code: 'expectedColon', found: '1' });
    expect(errorOf('{\n  "a": 1\n  "b": 2\n}')).toMatchObject({ code: 'expectedCommaOrEnd', line: 3, column: 3, found: '"', closer: '}' });
    expect(errorOf('[1 2]')).toMatchObject({ code: 'expectedCommaOrEnd', closer: ']' });
    expect(errorOf('{"a":1 // note\n}')).toMatchObject({ code: 'comment', column: 8 });
    expect(errorOf('[,1]')).toMatchObject({ code: 'expectedValue', found: ',' });
    expect(errorOf('[NaN]')).toMatchObject({ code: 'unexpectedChar', found: 'N' });
    expect(errorOf('{"a":')).toMatchObject({ code: 'unexpectedEnd' });
    expect(errorOf('"abc')).toMatchObject({ code: 'unexpectedEnd' });
    expect(errorOf('"a\nb"')).toMatchObject({ code: 'badString' });
    expect(errorOf('"\\x41"')).toMatchObject({ code: 'badEscape' });
    expect(errorOf('"\\u12"')).toMatchObject({ code: 'badEscape' });
    expect(errorOf('{} {}')).toMatchObject({ code: 'trailingText', column: 4 });
    expect(errorOf('   ')).toMatchObject({ code: 'empty' });
  });

  it('refuses numbers JSON does not allow', () => {
    for (const n of ['01', '1.', '.5', '1e', '+1', '-', '0x10']) expect(errorOf(n).code, n).toMatch(/badNumber|unexpectedChar/);
  });

  it('refuses nesting deeper than it reads, without overflowing', () => {
    expect(errorOf('['.repeat(5000) + ']'.repeat(5000)).code).toBe('tooDeep');
    expect(parseJson('['.repeat(500) + ']'.repeat(500)).ok).toBe(true);
  });
});
