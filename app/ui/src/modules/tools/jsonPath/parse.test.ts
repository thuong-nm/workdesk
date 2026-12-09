import { describe, expect, it } from 'vitest';
import { parseQuery, type QueryError } from './parse';

const error = (query: string): QueryError => {
  const r = parseQuery(query);
  if (r.ok) throw new Error(`${query} parsed`);
  return r.error;
};

describe('valid queries', () => {
  it.each([
    '$',
    '$.a',
    '$.*',
    '$..a',
    '$..*',
    '$..[0]',
    '$[0]',
    '$[-1]',
    '$[0,1]',
    '$[:]',
    '$[::]',
    '$[1:]',
    '$[:2]',
    '$[::-1]',
    '$[1:5:2]',
    '$[ 1 , 2 ]',
    "$['a']",
    '$["a"]',
    "$['a','b']",
    "$['\\'']",
    '$["\\""]',
    "$['\\b\\f\\n\\r\\t\\/\\\\']",
    "$['\\u00e9\\uD83D\\uDE00']",
    '$[*, 0, "a", 1:2, ?@]',
    '$.ünïcödé',
    '$._a1',
    '$.\u{1F600}',
    '$ .a',
    '$[?@.a]',
    '$[?@]',
    '$[? @.a]',
    '$[?$.a]',
    '$[?!@.a]',
    '$[?(@.a)]',
    '$[?!(@.a == 1)]',
    '$[?@.a == 1]',
    '$[?@.a==1&&@.b<2||!@.c]',
    "$[?@.a != 'x']",
    '$[?@.a <= -1.5e+3]',
    '$[?@.a >= 1E2]',
    '$[?@.a == -0]',
    '$[?@.a == true]',
    '$[?@.a == null]',
    '$[?@["a"][0] == $.b[-1]]',
    '$[?1 == 1]',
    '$[?length(@) < 3]',
    '$[?length(@.a) == 3]',
    '$[?count(@.*) == 1]',
    '$[?count(@..a) > 1]',
    "$[?match(@.timezone, 'Europe/.*')]",
    "$[?search(@.a, 'x')]",
    "$[?!match(@.a, 'x')]",
    '$[?value(@..color) == "red"]',
    '$[?length(value(@.a)) > 0]',
    "$[?match(@.a, value($..pattern))]",
    '$[?@[?@.b]]',
    '$..book[?(@.price < 10)]',
  ])('%s', (query) => {
    const r = parseQuery(query);
    expect(r.ok ? 'ok' : r.error).toBe('ok');
  });

  it('marks singular queries', () => {
    const singular = (q: string) => {
      const r = parseQuery(q);
      if (!r.ok) throw new Error(q);
      return r.query.singular;
    };
    expect(singular('$')).toBe(true);
    expect(singular("$.a['b'][0][-1]")).toBe(true);
    expect(singular('$.a[0,1]')).toBe(false);
    expect(singular('$.*')).toBe(false);
    expect(singular('$..a')).toBe(false);
    expect(singular('$[0:1]')).toBe(false);
  });
});

describe('errors say where and what', () => {
  it.each<[string, Partial<QueryError>]>([
    ['', { code: 'empty', at: 0 }],
    [' $', { code: 'leadingSpace', at: 0 }],
    ['$ ', { code: 'trailingSpace', at: 1 }],
    ['@.a', { code: 'currentOutsideFilter', at: 0 }],
    ['store.book', { code: 'noRoot', fix: '$.store.book' }],
    ['.store', { code: 'noRoot', fix: '$.store' }],
    ['#a', { code: 'noRoot', fix: undefined }],
    ['$store', { code: 'missingDot', at: 1, fix: '$.store' }],
    ['$.a b', { code: 'expectedSegment', at: 4, found: 'b' }],
    ['$.a]', { code: 'expectedSegment', at: 3, found: ']' }],
    ['$. a', { code: 'spaceAfterDot', at: 2 }],
    ['$.', { code: 'badShorthand', at: 2, found: undefined }],
    ['$.#', { code: 'badShorthand', at: 2, found: '#' }],
    ['$.1', { code: 'digitName', fix: '[1]' }],
    ['$.2nd', { code: 'digitName', fix: "['2nd']" }],
    ['$..0', { code: 'digitName', fix: '..[0]' }],
    ['$.first-name', { code: 'quoteName', at: 2, text: 'first-name', fix: "['first-name']" }],
    ['$.a.first-name.b', { code: 'quoteName', at: 4, fix: "['first-name']" }],
    ["$.['a']", { code: 'dotBeforeBracket', at: 1 }],
    ['$..', { code: 'expectedAfterDescendant', at: 3 }],
    ['$...a', { code: 'expectedAfterDescendant', at: 3, found: '.' }],
    ['$[]', { code: 'emptyBrackets', at: 1 }],
    ['$[ ]', { code: 'emptyBrackets', at: 1 }],
    ['$[0', { code: 'unclosedBracket', at: 3, open: 1, found: undefined }],
    ['$.a[0 1]', { code: 'unclosedBracket', at: 6, open: 3, found: '1' }],
    ['$[0,]', { code: 'trailingComma', at: 4 }],
    ['$[#]', { code: 'expectedSelector', at: 2, found: '#' }],
    ['$[name]', { code: 'unquotedName', at: 2, fix: "['name']" }],
    ['$[first-name]', { code: 'unquotedName', fix: "['first-name']" }],
    ['$[@.a]', { code: 'missingQuestion', at: 2 }],
    ['$..book[(@.length-1)]', { code: 'scriptExpression', at: 8 }],
    ["$['a", { code: 'unclosedString', at: 4, open: 2, text: "'" }],
    ['$["a\\\'"]', { code: 'badEscape', at: 4, text: "\\'" }],
    ["$['a\\\"']", { code: 'badEscape', at: 4, text: '\\"' }],
    ["$['\\x']", { code: 'badEscape', at: 3, text: '\\x' }],
    ["$['\\u12G4']", { code: 'badEscape', at: 3 }],
    ["$['\\uD800']", { code: 'loneSurrogate', at: 3, text: '\\uD800' }],
    ["$['\\uDC00']", { code: 'loneSurrogate', at: 3 }],
    ["$['\\uD800\\u0041']", { code: 'loneSurrogate', at: 3 }],
    ["$['a\tb']", { code: 'controlChar', at: 4 }],
    ['$[01]', { code: 'badInt', at: 2, text: '01' }],
    ['$[-0]', { code: 'badInt', at: 2, text: '-0' }],
    ['$[+1]', { code: 'badInt', at: 2, text: '+1' }],
    ['$[1.0]', { code: 'badInt', at: 2, text: '1.0' }],
    ['$[1e2]', { code: 'badInt', text: '1e2' }],
    ['$[1:-0]', { code: 'badInt', at: 4 }],
    ['$[9007199254740992]', { code: 'intRange', at: 2 }],
    ['$[-9007199254740992:]', { code: 'intRange', at: 2 }],
    ['$[?]', { code: 'expectedOperand', at: 3, found: ']' }],
    ['$[?@.a ==]', { code: 'expectedOperand', at: 9 }],
    ['$[?@.a == 01]', { code: 'badNumber', at: 10, text: '01' }],
    ['$[?@.a == 1.]', { code: 'badNumber', text: '1.' }],
    ['$[?@.a == .1]', { code: 'badNumber', text: '.1' }],
    ['$[?@.a == +1]', { code: 'expectedOperand', at: 10 }],
    ['$[?@.a == --1]', { code: 'badNumber' }],
    ['$[?@.a == 1e]', { code: 'badNumber', text: '1e' }],
    ['$[?(@.a == 1]', { code: 'unclosedParen', at: 12, open: 3 }],
    ['$[?@.a = 1]', { code: 'singleEquals', at: 7 }],
    ['$[?@.a === 1]', { code: 'tripleEquals', at: 7, fix: '==' }],
    ['$[?@.a & @.b]', { code: 'singleAnd', at: 7 }],
    ['$[?@.a | @.b]', { code: 'singlePipe', at: 7 }],
    ['$[?@.a and @.b]', { code: 'logicWord', at: 7, text: 'and' }],
    ['$[?@.a =~ /x/]', { code: 'regexOperator', at: 7 }],
    ['$[?@ == True]', { code: 'literalCase', at: 8, text: 'True', fix: 'true' }],
    ['$[?@ == NULL]', { code: 'literalCase', fix: 'null' }],
    ['$[?price > 1]', { code: 'bareWord', at: 3, text: 'price' }],
    ['$[?length (@) > 1]', { code: 'spaceBeforeParen', at: 9, fn: 'length' }],
    ['$[?foo(@.a)]', { code: 'unknownFunction', at: 3, fn: 'foo' }],
    ['$[?Length(@.a) > 1]', { code: 'unknownFunction', fn: 'Length' }],
    ['$[?length() > 1]', { code: 'arity', at: 3, fn: 'length', count: 1 }],
    ['$[?match(@.a)]', { code: 'arity', fn: 'match', count: 2 }],
    ['$[?match(@.a, @.b, @.c)]', { code: 'arity', count: 2 }],
    ['$[?length(@.*) < 3]', { code: 'argNotSingular', at: 10, fn: 'length', text: '@.*' }],
    ["$[?match(@[*], 'x')]", { code: 'argNotSingular', fn: 'match', text: '@[*]' }],
    ['$[?length(@.a == 1) > 1]', { code: 'argNotValue', at: 10, fn: 'length' }],
    ["$[?length(match(@.a, 'x')) > 1]", { code: 'argNotValue', fn: 'length' }],
    ['$[?count(1) == 1]', { code: 'argNotNodes', at: 9, fn: 'count' }],
    ['$[?value(length(@)) == 1]', { code: 'argNotNodes', fn: 'value' }],
    ['$[?@.a[*] == 1]', { code: 'compareNotSingular', at: 3, text: '@.a[*]' }],
    ['$[?@[0:0] == 0]', { code: 'compareNotSingular' }],
    ['$[?$[*] == 0]', { code: 'compareNotSingular', text: '$[*]' }],
    ['$[?1 == @..a]', { code: 'compareNotSingular', at: 8 }],
    ["$[?match(@.a, 'a.*') == true]", { code: 'compareLogical', at: 3, fn: 'match' }],
    ['$[?(@.a) == 1]', { code: 'compareTest', at: 3 }],
    ['$[?!@.a == 1]', { code: 'notComparison', at: 3 }],
    ['$[?length(@.a)]', { code: 'testValue', at: 3, fn: 'length' }],
    ['$[?count(@..*)]', { code: 'testValue', fn: 'count' }],
    ['$[?value(@..color)]', { code: 'testValue', fn: 'value' }],
    ['$[?true]', { code: 'literalTest', at: 3 }],
    ['$[?@.a && 1]', { code: 'literalTest', at: 10 }],
    ['$[?1 < @.a < 3]', { code: 'chainedComparison', at: 11 }],
    [`$${'[?@'.repeat(200)}`, { code: 'tooDeep' }],
    [`$[?${'('.repeat(200)}`, { code: 'tooDeep' }],
  ])('%s', (query, expected) => {
    expect(error(query)).toMatchObject(expected);
  });
});

describe('pattern warnings', () => {
  it('warns about a literal pattern that isn’t I-Regexp', () => {
    const r = parseQuery("$[?match(@.a, '\\\\d+')]");
    expect(r.ok && r.warnings).toEqual([{ code: 'badRegex', at: 14, fn: 'match', offset: 0, hint: { kind: 'shorthand', text: '\\d', fix: '[0-9]' } }]);
    const range = parseQuery("$[?search(@.a, 'a{3,1}')]");
    expect(range.ok && range.warnings).toMatchObject([{ code: 'badRegex', fn: 'search' }]);
  });

  it('says nothing about a valid one or a pattern taken from the document', () => {
    expect(parseQuery("$[?match(@.a, '[0-9]+')]")).toMatchObject({ ok: true, warnings: [] });
    expect(parseQuery('$[?match(@.a, $.p)]')).toMatchObject({ ok: true, warnings: [] });
  });
});
