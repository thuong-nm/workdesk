import { describe, expect, it } from 'vitest';
import { parseJson, printJson } from '../jsonFormat/logic';
import { MAX_NODES, MAX_ROWS, OUTPUT_CHARS, printNode, ROW_CHARS, runJsonPath, type RunInput, type RunResult } from './logic';

const input = (json: string, query: string, extra: Partial<RunInput> = {}): RunInput => ({ json, query, pretty: false, output: 'values', ...extra });

function done(r: RunResult) {
  if (r.kind !== 'done') throw new Error(`not done: ${JSON.stringify(r)}`);
  return r;
}

describe('printNode', () => {
  const doc = parseJson('{"a": [1, 2.50, {"b": null}], "c": {}, "d": [], "e": "x\\ny", "big": 12345678901234567890}');
  if (!doc.ok) throw new Error('setup');

  it('prints like the JSON tool, pretty with 2 spaces or compact', () => {
    expect(printNode(doc.value, true).text).toBe(printJson(doc.value, { indent: '2', sortKeys: false }));
    expect(printNode(doc.value, false).text).toBe(printJson(doc.value, { indent: null, sortKeys: false }));
  });

  it('starts nested lines with the padding', () => {
    const arr = parseJson('[1]');
    if (!arr.ok) throw new Error('setup');
    expect(printNode(arr.value, true, Infinity, '  ').text).toBe('[\n    1\n  ]');
  });

  it('stops at the limit', () => {
    expect(printNode(doc.value, false, 10)).toEqual({ text: '{"a":[1,2.', cut: true });
    expect(printNode(doc.value, false, 1000).cut).toBe(false);
  });

  it('never cuts a surrogate pair in half', () => {
    const s = parseJson('"a😀"');
    if (!s.ok) throw new Error('setup');
    expect(printNode(s.value, false, 3)).toEqual({ text: '"a', cut: true });
  });
});

describe('runJsonPath', () => {
  it('says what is wrong with the JSON first', () => {
    expect(runJsonPath(input('{"a": 1,}', '$.a'))).toMatchObject({ kind: 'json', error: { code: 'trailingComma', line: 1, column: 9 } });
  });

  it('only checks the JSON without a query', () => {
    expect(runJsonPath(input('{"a": 1}', ''))).toEqual({ kind: 'valid' });
  });

  it('gives a query error', () => {
    expect(runJsonPath(input('{"a": 1}', '$.a[0'))).toMatchObject({ kind: 'query', error: { code: 'unclosedBracket' } });
  });

  it('lists the matches with their paths and the values as a JSON array, numbers as written', () => {
    const r = done(runJsonPath(input('{"id": 12345678901234567890, "price": 1.50, "tags": ["x"]}', '$.*')));
    expect(r.count).toBe(3);
    expect(r.rows).toEqual([
      { path: "$['id']", value: '12345678901234567890', cut: false },
      { path: "$['price']", value: '1.50', cut: false },
      { path: "$['tags']", value: '["x"]', cut: false },
    ]);
    expect(r.output).toBe('[12345678901234567890,1.50,["x"]]');
    expect(r.shown).toBe(3);
  });

  it('prints the output pretty', () => {
    const r = done(runJsonPath(input('{"a": {"b": [1, 2]}, "c": 3}', '$.*', { pretty: true })));
    expect(r.output).toBe('[\n  {\n    "b": [\n      1,\n      2\n    ]\n  },\n  3\n]');
    expect(r.rows[0].value).toBe('{\n  "b": [\n    1,\n    2\n  ]\n}');
  });

  it('gives the paths instead of the values', () => {
    const r = done(runJsonPath(input('{"it\'s": [1, 2]}', "$..[*]", { output: 'paths' })));
    expect(JSON.parse(r.output)).toEqual(["$['it\\'s']", "$['it\\'s'][0]", "$['it\\'s'][1]"]);
    expect(done(runJsonPath(input('{"a": 1}', '$.b', { pretty: true }))).output).toBe('[]');
  });

  it('lists the first MAX_ROWS matches and cuts long values', () => {
    const many = `[${Array.from({ length: MAX_ROWS + 5 }, (_, k) => k).join(',')}]`;
    const r = done(runJsonPath(input(many, '$[*]')));
    expect(r.count).toBe(MAX_ROWS + 5);
    expect(r.rows).toHaveLength(MAX_ROWS);
    expect(JSON.parse(r.output)).toHaveLength(MAX_ROWS + 5);

    const long = done(runJsonPath(input(`["${'x'.repeat(ROW_CHARS * 2)}"]`, '$[0]')));
    expect(long.rows[0].cut).toBe(true);
    expect(long.rows[0].value).toHaveLength(ROW_CHARS);
  });

  it('keeps the output to whole items within OUTPUT_CHARS', () => {
    const item = 'y'.repeat(1000);
    const count = Math.ceil(OUTPUT_CHARS / 1000) + 10;
    const r = done(runJsonPath(input(`[${Array.from({ length: count }, () => `"${item}"`).join(',')}]`, '$[*]')));
    expect(r.count).toBe(count);
    expect(r.shown).toBeLessThan(count);
    expect(r.output.length).toBeLessThanOrEqual(OUTPUT_CHARS + 1);
    expect(JSON.parse(r.output)).toHaveLength(r.shown);
  });

  it('stops a query that selects too much', () => {
    // 1,500 nested arrays: $..* gives 1,499 nodes, $..*..* over a million (1,499 × 1,498 / 2).
    const deep = '['.repeat(1500) + ']'.repeat(1500);
    expect(done(runJsonPath(input(deep, '$..*'))).count).toBe(1499);
    expect(runJsonPath(input(deep, '$..*..*'))).toEqual({ kind: 'tooMany', limit: MAX_NODES });
  });
});
