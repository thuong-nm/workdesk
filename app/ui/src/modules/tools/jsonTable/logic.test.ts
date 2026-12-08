import { describe, expect, it } from 'vitest';
import { parseJson } from '../jsonFormat/logic';
import { cellKind, cellText, csvField, toCsv, toTable, type CsvOptions, type Table } from './logic';

const table = (json: string, flatten = true): Table => {
  const parsed = parseJson(json);
  if (!parsed.ok) throw new Error(parsed.error.code);
  const r = toTable(parsed.value, flatten);
  if (!r.ok) throw new Error(r.error);
  return r.table;
};
const texts = (t: Table) => t.rows.map((row) => t.columns.map((_, i) => cellText(row[i])));
const CSV: CsvOptions = { delimiter: 'comma', header: true };

describe('JSON to a table', () => {
  it('makes a column of every key, in the order first met', () => {
    const t = table('[{"id":1,"name":"An"},{"name":"B\\u00ecnh","email":"b@example.com"},{}]');
    expect(t.columns).toEqual(['id', 'name', 'email']);
    expect(texts(t)).toEqual([
      ['1', 'An', ''],
      ['', 'Bình', 'b@example.com'],
      ['', '', ''],
    ]);
  });

  it('flattens nested objects into dot paths, or shows them as JSON', () => {
    const json = '[{"a":{"b":{"c":1},"d":[1,{"x":2}]},"e":{}}]';
    expect(table(json).columns).toEqual(['a.b.c', 'a.d', 'e']);
    expect(texts(table(json))).toEqual([['1', '[1,{"x":2}]', '{}']]);
    expect(table(json, false).columns).toEqual(['a', 'e']);
    expect(texts(table(json, false))).toEqual([['{"b":{"c":1},"d":[1,{"x":2}]}', '{}']]);
  });

  it('reads a single object, arrays of arrays and arrays of plain values', () => {
    expect(texts(table('{"x":true,"y":null}'))).toEqual([['true', '']]);
    expect(table('[[1,2],[3,4,5]]').columns).toEqual(['1', '2', '3']);
    expect(texts(table('[[1,2],[3,4,5]]'))).toEqual([
      ['1', '2', ''],
      ['3', '4', '5'],
    ]);
    expect(table('["a",2,null]').columns).toEqual(['value']);
    expect(texts(table('["a",2,null]'))).toEqual([['a'], ['2'], ['']]);
    expect(table('[]')).toEqual({ columns: [], rows: [] });
  });

  it('keeps big numbers exactly as written', () => {
    expect(texts(table('[{"id":12345678901234567890,"p":1.50}]'))).toEqual([['12345678901234567890', '1.50']]);
  });

  it('refuses a lone value', () => {
    const parsed = parseJson('"just text"');
    expect(parsed.ok && toTable(parsed.value, true)).toEqual({ ok: false, error: 'notTable' });
  });

  it('knows what a cell holds', () => {
    const [row] = table('[{"s":"x","n":-1e3,"b":false,"z":null,"o":[1]}]').rows;
    expect(row.map(cellKind)).toEqual(['string', 'number', 'boolean', 'empty', 'json']);
    expect(cellKind(undefined)).toBe('empty');
  });
});

describe('CSV', () => {
  it('quotes fields the RFC 4180 way', () => {
    expect(csvField('plain', ',')).toBe('plain');
    expect(csvField('a,b', ',')).toBe('"a,b"');
    expect(csvField('a,b', ';')).toBe('a,b');
    expect(csvField('say "hi"', ',')).toBe('"say ""hi"""');
    expect(csvField('two\nlines', '\t')).toBe('"two\nlines"');
  });

  it('writes a header and rows, with the chosen delimiter and line break', () => {
    const t = table('[{"name":"L\\u00ea \\"C\\u01b0\\u1eddng\\", Jr.","n":1},{"name":"An;B","n":2}]');
    expect(toCsv(t, CSV)).toBe('name,n\n"Lê ""Cường"", Jr.",1\nAn;B,2');
    expect(toCsv(t, { delimiter: 'semicolon', header: false, newline: '\r\n' })).toBe('"Lê ""Cường"", Jr.";1\r\n"An;B";2');
    expect(toCsv(t, { delimiter: 'tab', header: true })).toBe('name\tn\n"Lê ""Cường"", Jr."\t1\nAn;B\t2');
  });

  it('writes an empty lone field as "" and nothing for no columns', () => {
    expect(toCsv(table('["a",null]'), CSV)).toBe('value\na\n""');
    expect(toCsv(table('[]'), CSV)).toBe('');
  });
});
