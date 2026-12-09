import { describe, expect, it } from 'vitest';
import { formatSql, type SqlOptions } from './logic';

const OPTIONS: SqlOptions = { dialect: 'sql', keywordCase: 'upper', indent: '2', blankLines: 1 };
const pretty = (sql: string, options: Partial<SqlOptions> = {}) => {
  const r = formatSql(sql, { ...OPTIONS, ...options });
  if (!r.ok) throw new Error(JSON.stringify(r.error));
  return r.text;
};
const errorOf = (sql: string, options: Partial<SqlOptions> = {}) => {
  const r = formatSql(sql, { ...OPTIONS, ...options });
  if (r.ok) throw new Error(`formatted: ${r.text}`);
  return r.error;
};

describe('formatting SQL', () => {
  it('puts each clause on its own line, keywords in the chosen case', () => {
    expect(pretty('select a, b from t where x = 1 and y in (1,2)')).toBe('SELECT\n  a,\n  b\nFROM\n  t\nWHERE\n  x = 1\n  AND y IN (1, 2)');
    expect(pretty('SELECT a FROM t', { keywordCase: 'lower' })).toBe('select\n  a\nfrom\n  t');
    expect(pretty('Select a From t', { keywordCase: 'preserve' })).toBe('Select\n  a\nFrom\n  t');
  });

  it('cases data types and known functions with the keywords, and leaves names as written', () => {
    expect(pretty('select cast(Price as varchar(10)), count(*) from Orders')).toBe('SELECT\n  CAST(Price AS VARCHAR(10)),\n  COUNT(*)\nFROM\n  Orders');
    expect(pretty('SELECT My_Func(x) FROM t', { keywordCase: 'lower' })).toBe('select\n  My_Func (x)\nfrom\n  t');
  });

  it('indents with 2 or 4 spaces or a tab', () => {
    expect(pretty('select a from t', { indent: '4' })).toBe('SELECT\n    a\nFROM\n    t');
    expect(pretty('select a from t', { indent: 'tab' })).toBe('SELECT\n\ta\nFROM\n\tt');
  });

  it('puts the chosen number of blank lines between statements', () => {
    expect(pretty('select a from t; select b from u', { blankLines: 0 })).toBe('SELECT\n  a\nFROM\n  t;\nSELECT\n  b\nFROM\n  u');
    expect(pretty('select a from t; select b from u', { blankLines: 2 })).toBe('SELECT\n  a\nFROM\n  t;\n\n\nSELECT\n  b\nFROM\n  u');
  });

  it('reads what each dialect has', () => {
    expect(pretty('select `a` from t', { dialect: 'mysql' })).toBe('SELECT\n  `a`\nFROM\n  t');
    expect(pretty('select [a] from t where b = @x', { dialect: 'transactsql' })).toBe('SELECT\n  [a]\nFROM\n  t\nWHERE\n  b = @x');
    expect(pretty('select a from t where b = $1', { dialect: 'postgresql' })).toBe('SELECT\n  a\nFROM\n  t\nWHERE\n  b = $1');
  });

  it('gives an empty output for an empty input', () => {
    expect(formatSql(' \n ', OPTIONS)).toEqual({ ok: true, text: '' });
  });
});

describe('what it can not format', () => {
  it('points at a character the dialect does not read', () => {
    expect(errorOf('select a\nfrom t\nwhere y = €')).toEqual({ code: 'unexpectedChar', line: 3, column: 11, found: '€' });
    // Backticks are MySQL's: PostgreSQL stops at the first one, though it is closed.
    expect(errorOf('select `a` from t', { dialect: 'postgresql' })).toEqual({ code: 'unexpectedChar', line: 1, column: 8, found: '`' });
  });

  it('finds a quote that is never closed', () => {
    expect(errorOf("select 'abc from t", { dialect: 'mysql' })).toEqual({ code: 'unclosedQuote', line: 1, column: 8, quote: "'" });
    expect(errorOf('select "abc from t', { dialect: 'postgresql' })).toEqual({ code: 'unclosedQuote', line: 1, column: 8, quote: '"' });
    expect(errorOf('select [a from t', { dialect: 'transactsql' })).toEqual({ code: 'unclosedQuote', line: 1, column: 8, quote: '[' });
    expect(errorOf('select $$abc', { dialect: 'postgresql' })).toEqual({ code: 'unclosedQuote', line: 1, column: 8, quote: '$$' });
  });

  it('says where a statement goes wrong or stops too early', () => {
    expect(errorOf("select 'abc' from t where )")).toEqual({ code: 'unexpectedToken', line: 1, column: 27, found: ')' });
    expect(errorOf('select a\nfrom t\nwhere (x = 1')).toEqual({ code: 'unexpectedEnd', line: 3, column: 13 });
  });
});
