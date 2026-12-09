import { describe, expect, it } from 'vitest';
import { jsonNumber, jsonToYaml, yamlToJson, type ConvertResult } from './logic';

const ok = (r: ConvertResult) => {
  if (!r.ok) throw new Error(JSON.stringify(r));
  return r;
};
const toYaml = (json: string, indent: '2' | '4' = '2') => ok(jsonToYaml(json, indent)).text;
const toJson = (yaml: string, indent: '2' | '4' = '2') => ok(yamlToJson(yaml, indent)).text;
const yamlError = (yaml: string) => {
  const r = yamlToJson(yaml, '2');
  if (r.ok || !('yaml' in r)) throw new Error(JSON.stringify(r));
  return r.yaml;
};

describe('JSON to YAML', () => {
  it('writes block YAML with the chosen indent, keys in order', () => {
    // "y" is a YAML 1.1 boolean: quoted, so that an older reader keeps it a key named y.
    expect(toYaml('{"b":1,"a":[1,{"x":true,"y":null}],"e":{},"f":[]}')).toBe('b: 1\na:\n  - 1\n  - x: true\n    "y": null\ne: {}\nf: []\n');
    expect(toYaml('{"a":{"b":[1]}}', '4')).toBe('a:\n    b:\n        - 1\n');
    expect(toYaml('{"2":"two","1":"one"}')).toBe('"2": two\n"1": one\n');
  });

  it('keeps big integers and decimals exactly as written', () => {
    expect(toYaml('{"id":12345678901234567890,"price":1.50,"tiny":1E-7,"neg":-0}')).toBe('id: 12345678901234567890\nprice: 1.50\ntiny: 1E-7\nneg: -0\n');
  });

  it('quotes strings a YAML reader would take for something else', () => {
    expect(toYaml('["yes","no","on","123","1.50","true","null","~","2024-01-01","0755","a: b","- x"," lead",""]')).toBe(
      '- "yes"\n- "no"\n- "on"\n- "123"\n- "1.50"\n- "true"\n- "null"\n- "~"\n- "2024-01-01"\n- "0755"\n- "a: b"\n- "- x"\n- " lead"\n- ""\n',
    );
  });

  it('writes escapes and line breaks as YAML does', () => {
    expect(toYaml('{"text":"line 1\\nline 2\\n","tab":"a\\u0001b","vi":"Xin ch\\u00e0o"}')).toBe('text: |\n  line 1\n  line 2\ntab: "a\\x01b"\nvi: Xin chào\n');
  });

  it('writes a lone value, and nothing for nothing', () => {
    expect(toYaml('"hello"')).toBe('hello\n');
    expect(toYaml('42')).toBe('42\n');
    expect(toYaml('  ')).toBe('');
  });

  it('says where the JSON is wrong', () => {
    const r = jsonToYaml('{"a":1,}', '2');
    expect(!r.ok && 'json' in r && r.json).toMatchObject({ code: 'trailingComma', line: 1, column: 8 });
  });
});

describe('YAML to JSON', () => {
  it('writes JSON with the chosen indent, keys in order', () => {
    expect(toJson('b: 1\na: [x, {c: true}]\n2: two\n')).toBe('{\n  "b": 1,\n  "a": [\n    "x",\n    {\n      "c": true\n    }\n  ],\n  "2": "two"\n}');
    expect(toJson('a: {b: 1}', '4')).toBe('{\n    "a": {\n        "b": 1\n    }\n}');
  });

  it('keeps big integers and decimals exactly as written', () => {
    expect(toJson('[12345678901234567890, 1.50, -3, +12, .5, 007, 1e10, 2.0E-3, 0x1F, 0o17, 0xFFFFFFFFFFFFFFFFFF]', '2').replace(/\s+/g, '')).toBe(
      '[12345678901234567890,1.50,-3,12,0.5,7,1e10,2.0e-3,31,15,4722366482869645213695]',
    );
  });

  it('writes .inf and .nan as null and says so', () => {
    const r = ok(yamlToJson('[.inf, -.Inf, .nan, 1]', '2'));
    expect(r.text.replace(/\s+/g, '')).toBe('[null,null,null,1]');
    expect(r.nonFinite).toBe(true);
    expect(ok(yamlToJson('[1]', '2')).nonFinite).toBe(false);
  });

  it('resolves anchors, aliases and merge keys', () => {
    const yaml = 'base: &b {x: 1, y: 2}\ncopy: *b\nmerged:\n  <<: *b\n  y: 3\n';
    expect(JSON.parse(toJson(yaml))).toEqual({ base: { x: 1, y: 2 }, copy: { x: 1, y: 2 }, merged: { x: 1, y: 3 } });
  });

  it('turns several documents into an array, and says how many', () => {
    const r = ok(yamlToJson('a: 1\n---\nb: 2\n---\n- 3\n', '2'));
    expect(JSON.parse(r.text)).toEqual([{ a: 1 }, { b: 2 }, [3]]);
    expect(r.documents).toBe(3);
    expect(ok(yamlToJson('a: 1\n', '2')).documents).toBe(1);
  });

  it('writes keys that are not strings as JSON keys', () => {
    expect(JSON.parse(toJson('1: a\n1.50: b\ntrue: c\n~: d\n? [x, y]\n: e\n'))).toEqual({ '1': 'a', '1.50': 'b', true: 'c', null: 'd', '["x","y"]': 'e' });
  });

  it('reads plain YAML 1.2: dates and yes stay strings, comments go', () => {
    expect(JSON.parse(toJson('# settings\nday: 2024-01-01  # a date\nok: yes\nversion: "1.50"\n'))).toEqual({ day: '2024-01-01', ok: 'yes', version: '1.50' });
  });

  it('gives nothing for nothing, and null for an empty document', () => {
    expect(toJson('  \n')).toBe('');
    expect(toJson('# just a comment\n')).toBe('');
    expect(toJson('---\n')).toBe('null');
  });

  it('round-trips through YAML without changing a number', () => {
    const json = '{\n  "id": 12345678901234567890,\n  "price": 1.50,\n  "list": [\n    "yes",\n    "0755",\n    true,\n    null\n  ]\n}';
    expect(toJson(toYaml(json))).toBe(json);
  });
});

describe('what is not YAML', () => {
  it('says where, and why', () => {
    expect(yamlError('a: 1\na: 2\n')).toMatchObject({ code: 'duplicateKey', line: 2, column: 1, detail: 'a' });
    expect(yamlError('1: a\n1: b\n')).toMatchObject({ code: 'duplicateKey', line: 2 });
    expect(yamlError('a:\n\tb: 1\n')).toMatchObject({ code: 'tabIndent', line: 2, column: 1 });
    expect(yamlError('a:\n  b: 1\n c: 2\n')).toMatchObject({ code: 'badIndent', line: 3 });
    expect(yamlError('a: "abc\nb: 1\n')).toMatchObject({ code: 'unclosedQuote', detail: '"' });
    expect(yamlError("a: 'abc\n")).toMatchObject({ code: 'unclosedQuote', detail: "'" });
    expect(yamlError('a: [1, 2\nb: 3\n')).toMatchObject({ code: 'unclosedFlow', detail: ']' });
    expect(yamlError('a: {x: 1\n')).toMatchObject({ code: 'unclosedFlow', detail: '}' });
    expect(yamlError('a: 1\nb\nc: 2\n')).toMatchObject({ code: 'missingValue', line: 2 });
    expect(yamlError('a: [\n  - 1\n]\n')).toMatchObject({ code: 'blockInFlow', line: 2, column: 3 });
    expect(yamlError('a: "\\q"\n')).toMatchObject({ code: 'badEscape', line: 1, column: 5 });
    expect(yamlError('a: @foo\n')).toMatchObject({ code: 'reservedStart', detail: '@' });
    expect(yamlError('a: 1\n]\n')).toMatchObject({ code: 'unexpected', line: 2, column: 1 });
  });

  it('finds an alias with no anchor', () => {
    expect(yamlError('x: 1\ny: *nope\n')).toEqual({ code: 'unknownAlias', line: 2, column: 4, detail: 'nope' });
  });

  it('refuses a loop and a billion laughs', () => {
    expect(yamlError('a: &a [1, *a]\n')).toEqual({ code: 'recursive' });
    const laughs = ['a: &a [x,x,x,x,x,x,x,x,x,x]'];
    for (const n of ['b', 'c', 'd', 'e']) laughs.push(`${n}: &${n} [${Array(10).fill(`*${String.fromCharCode(n.charCodeAt(0) - 1)}`).join(',')}]`);
    expect(yamlError(laughs.join('\n'))).toEqual({ code: 'aliasLimit' });
  });

  it('passes on what it has no words for, without the position the view adds', () => {
    const e = yamlError('a: &x &y 1\n');
    expect(e).toMatchObject({ code: 'other', line: 1, column: 7 });
    expect(e.detail).toBe('A node can have at most one anchor');
  });
});

describe('numbers', () => {
  it('writes a YAML number the JSON way', () => {
    expect(jsonNumber('+1.50e+3', 1500)).toBe('1.50e+3');
    expect(jsonNumber('-.5', -0.5)).toBe('-0.5');
    expect(jsonNumber('1.', 1)).toBe('1.0');
    expect(jsonNumber('1_000', 1000)).toBe('1000');
    // YAML 1.1 octal: the library read 493, not 755.
    expect(jsonNumber('0755', 493)).toBe('493');
    expect(jsonNumber('-0x10', -16)).toBe('-16');
    expect(jsonNumber('.inf', Infinity)).toBeNull();
  });
});
