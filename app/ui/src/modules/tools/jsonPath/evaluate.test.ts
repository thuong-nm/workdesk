import { describe, expect, it } from 'vitest';
import { parseJson } from '../jsonFormat/logic';
import { evaluateQuery, normalizedPath, sliceIndexes, TooMany } from './evaluate';
import { printNode } from './logic';
import { parseQuery } from './parse';

/** [normalized path, compact value] of each match. */
function run(json: string, query: string): [string, string][] {
  const doc = parseJson(json);
  if (!doc.ok) throw new Error(`bad JSON in the test: ${JSON.stringify(doc.error)}`);
  const q = parseQuery(query);
  if (!q.ok) throw new Error(`${query}: ${JSON.stringify(q.error)}`);
  return evaluateQuery(q.query, doc.value).map((f) => [normalizedPath(f.loc), printNode(f.node, false).text]);
}

const values = (json: string, query: string) => run(json, query).map(([, v]) => JSON.parse(v) as unknown);
const paths = (json: string, query: string) => run(json, query).map(([p]) => p);

// RFC 9535 Figure 1.
const BOOKSTORE = `{ "store": {
    "book": [
      { "category": "reference",
        "author": "Nigel Rees",
        "title": "Sayings of the Century",
        "price": 8.95
      },
      { "category": "fiction",
        "author": "Evelyn Waugh",
        "title": "Sword of Honour",
        "price": 12.99
      },
      { "category": "fiction",
        "author": "Herman Melville",
        "title": "Moby Dick",
        "isbn": "0-553-21311-3",
        "price": 8.99
      },
      { "category": "fiction",
        "author": "J. R. R. Tolkien",
        "title": "The Lord of the Rings",
        "isbn": "0-395-19395-8",
        "price": 22.99
      }
    ],
    "bicycle": {
      "color": "red",
      "price": 399
    }
  }
}`;

describe('the bookstore (RFC 9535 Table 2)', () => {
  it('$.store.book[*].author', () => {
    expect(values(BOOKSTORE, '$.store.book[*].author')).toEqual(['Nigel Rees', 'Evelyn Waugh', 'Herman Melville', 'J. R. R. Tolkien']);
  });

  it('$..author', () => {
    expect(run(BOOKSTORE, '$..author')).toEqual([
      ["$['store']['book'][0]['author']", '"Nigel Rees"'],
      ["$['store']['book'][1]['author']", '"Evelyn Waugh"'],
      ["$['store']['book'][2]['author']", '"Herman Melville"'],
      ["$['store']['book'][3]['author']", '"J. R. R. Tolkien"'],
    ]);
  });

  it('$.store.*', () => {
    expect(paths(BOOKSTORE, '$.store.*')).toEqual(["$['store']['book']", "$['store']['bicycle']"]);
  });

  it('$.store..price keeps the numbers as written', () => {
    expect(run(BOOKSTORE, '$.store..price').map(([, v]) => v)).toEqual(['8.95', '12.99', '8.99', '22.99', '399']);
  });

  it('$..book[2], [2].author, [2].publisher, [-1]', () => {
    expect(paths(BOOKSTORE, '$..book[2]')).toEqual(["$['store']['book'][2]"]);
    expect(values(BOOKSTORE, '$..book[2].author')).toEqual(['Herman Melville']);
    expect(values(BOOKSTORE, '$..book[2].publisher')).toEqual([]);
    expect(paths(BOOKSTORE, '$..book[-1]')).toEqual(["$['store']['book'][3]"]);
  });

  it('$..book[0,1] and $..book[:2]', () => {
    const two = ["$['store']['book'][0]", "$['store']['book'][1]"];
    expect(paths(BOOKSTORE, '$..book[0,1]')).toEqual(two);
    expect(paths(BOOKSTORE, '$..book[:2]')).toEqual(two);
  });

  it('$..book[?@.isbn] and $..book[?@.price<10]', () => {
    expect(paths(BOOKSTORE, '$..book[?@.isbn]')).toEqual(["$['store']['book'][2]", "$['store']['book'][3]"]);
    expect(values(BOOKSTORE, '$..book[?@.price<10].title')).toEqual(['Sayings of the Century', 'Moby Dick']);
  });

  it('the Goessner style with parentheses works too', () => {
    expect(values(BOOKSTORE, '$..book[?(@.price < 10)].title')).toEqual(['Sayings of the Century', 'Moby Dick']);
  });

  it('$..* lists every member value and array element', () => {
    const all = paths(BOOKSTORE, '$..*');
    expect(all).toHaveLength(27);
    expect(all.slice(0, 4)).toEqual(["$['store']", "$['store']['book']", "$['store']['bicycle']", "$['store']['book'][0]"]);
  });

  it('match() on the authors', () => {
    expect(values(BOOKSTORE, "$..book[?match(@.author, 'J.*')].author")).toEqual(['J. R. R. Tolkien']);
  });
});

describe('selectors (RFC 9535 §2.3 examples)', () => {
  it('name selector', () => {
    const json = '{"o": {"j j": {"k.k": 3}}, "\'": {"@": 2}}';
    expect(run(json, "$.o['j j']")).toEqual([["$['o']['j j']", '{"k.k":3}']]);
    expect(run(json, "$.o['j j']['k.k']")).toEqual([["$['o']['j j']['k.k']", '3']]);
    expect(run(json, '$.o["j j"]["k.k"]')).toEqual([["$['o']['j j']['k.k']", '3']]);
    expect(run(json, `$["'"]["@"]`)).toEqual([["$['\\'']['@']", '2']]);
  });

  it('wildcard selector', () => {
    const json = '{"o": {"j": 1, "k": 2}, "a": [5, 3]}';
    expect(run(json, '$[*]')).toEqual([
      ["$['o']", '{"j":1,"k":2}'],
      ["$['a']", '[5,3]'],
    ]);
    expect(values(json, '$.o[*]')).toEqual([1, 2]);
    expect(values(json, '$.o[*, *]')).toEqual([1, 2, 1, 2]);
    expect(values(json, '$.a[*]')).toEqual([5, 3]);
  });

  it('index selector', () => {
    expect(run('["a","b"]', '$[1]')).toEqual([['$[1]', '"b"']]);
    expect(run('["a","b"]', '$[-2]')).toEqual([['$[0]', '"a"']]);
    expect(run('["a","b"]', '$[2]')).toEqual([]);
    expect(run('["a","b"]', '$[-3]')).toEqual([]);
    expect(run('{"0": 1}', '$[0]')).toEqual([]);
  });

  it('array slice selector', () => {
    const json = '["a", "b", "c", "d", "e", "f", "g"]';
    expect(values(json, '$[1:3]')).toEqual(['b', 'c']);
    expect(values(json, '$[5:]')).toEqual(['f', 'g']);
    expect(values(json, '$[1:5:2]')).toEqual(['b', 'd']);
    expect(values(json, '$[5:1:-2]')).toEqual(['f', 'd']);
    expect(values(json, '$[::-1]')).toEqual(['g', 'f', 'e', 'd', 'c', 'b', 'a']);
    expect(values(json, '$[1:3:0]')).toEqual([]);
    expect(values(json, '$[-2:]')).toEqual(['f', 'g']);
    expect(values(json, '$[:-5]')).toEqual(['a', 'b']);
    expect(values(json, '$[-100:100]')).toHaveLength(7);
    expect(values(json, '$[100:-100:-1]')).toEqual(['g', 'f', 'e', 'd', 'c', 'b', 'a']);
    expect(values(json, '$[ 1 : 3 : 1 ]')).toEqual(['b', 'c']);
  });

  it('slice bounds as the RFC computes them', () => {
    expect([...sliceIndexes(5, null, null, -2)]).toEqual([4, 2, 0]);
    expect([...sliceIndexes(5, 3, 0, -1)]).toEqual([3, 2, 1]);
    expect([...sliceIndexes(0, null, null, null)]).toEqual([]);
    expect([...sliceIndexes(3, 9007199254740991, null, -9007199254740991)]).toEqual([2]);
  });

  const FILTER = `{
    "a": [3, 5, 1, 2, 4, 6, {"b": "j"}, {"b": "k"}, {"b": {}}, {"b": "kilo"}],
    "o": {"p": 1, "q": 2, "r": 3, "s": 5, "t": {"u": 6}},
    "e": "f"
  }`;

  it('filter selector (RFC Table 12)', () => {
    expect(run(FILTER, "$.a[?@.b == 'kilo']")).toEqual([["$['a'][9]", '{"b":"kilo"}']]);
    expect(paths(FILTER, "$.a[?(@.b == 'kilo')]")).toEqual(["$['a'][9]"]);
    expect(paths(FILTER, '$.a[?@>3.5]')).toEqual(["$['a'][1]", "$['a'][4]", "$['a'][5]"]);
    expect(paths(FILTER, '$.a[?@.b]')).toEqual(["$['a'][6]", "$['a'][7]", "$['a'][8]", "$['a'][9]"]);
    expect(paths(FILTER, '$[?@.*]')).toEqual(["$['a']", "$['o']"]);
    expect(paths(FILTER, '$[?@[?@.b]]')).toEqual(["$['a']"]);
    expect(paths(FILTER, '$.o[?@<3, ?@<3]')).toEqual(["$['o']['p']", "$['o']['q']", "$['o']['p']", "$['o']['q']"]);
    expect(paths(FILTER, '$.a[?@<2 || @.b == "k"]')).toEqual(["$['a'][2]", "$['a'][7]"]);
    expect(paths(FILTER, '$.a[?match(@.b, "[jk]")]')).toEqual(["$['a'][6]", "$['a'][7]"]);
    expect(paths(FILTER, '$.a[?search(@.b, "[jk]")]')).toEqual(["$['a'][6]", "$['a'][7]", "$['a'][9]"]);
    expect(paths(FILTER, '$.o[?@>1 && @<4]')).toEqual(["$['o']['q']", "$['o']['r']"]);
    expect(paths(FILTER, '$.o[?@.u || @.x]')).toEqual(["$['o']['t']"]);
    expect(values(FILTER, '$.a[?@.b == $.x]')).toEqual([3, 5, 1, 2, 4, 6]);
    expect(values(FILTER, '$.a[?@ == @]')).toHaveLength(10);
  });

  it('negation and precedence', () => {
    expect(values(FILTER, '$.a[?!@.b]')).toEqual([3, 5, 1, 2, 4, 6]);
    expect(values(FILTER, '$.a[?!(@ > 2)]')).toHaveLength(6); // 1, 2 and the four objects
    expect(values(FILTER, '$.a[?@ == 1 || @ == 2 && @ == 3]')).toEqual([1]);
    expect(values(FILTER, '$.a[?(@ == 1 || @ == 2) && @ < 2]')).toEqual([1]);
    expect(values(FILTER, '$.a[?@<2||@>5]')).toEqual([1, 6]);
  });
});

describe('comparisons (RFC 9535 Table 11)', () => {
  const json = '{"obj": {"x": "y"}, "arr": [2, 3]}';
  const holds = (expr: string) => run(json, `$[?${expr}]`).length === 2;
  it.each([
    ['$.absent1 == $.absent2', true],
    ['$.absent1 <= $.absent2', true],
    ["$.absent == 'g'", false],
    ['$.absent1 != $.absent2', false],
    ["$.absent != 'g'", true],
    ['1 <= 2', true],
    ['1 > 2', false],
    ["13 == '13'", false],
    ["'a' <= 'b'", true],
    ["'a' > 'b'", false],
    ['$.obj == $.arr', false],
    ['$.obj != $.arr', true],
    ['$.obj == $.obj', true],
    ['$.obj != $.obj', false],
    ['$.arr == $.arr', true],
    ['$.arr != $.arr', false],
    ['$.obj == 17', false],
    ['$.obj != 17', true],
    ['$.obj <= $.arr', false],
    ['$.obj < $.arr', false],
    ['$.obj <= $.obj', true],
    ['$.arr <= $.arr', true],
    ['1 <= $.arr', false],
    ['1 >= $.arr', false],
    ['1 > $.arr', false],
    ['1 < $.arr', false],
    ['true <= true', true],
    ['true > true', false],
  ])('%s is %s', (expr, expected) => {
    expect(holds(expr)).toBe(expected);
  });

  it('compares numbers exactly, whatever their notation', () => {
    const doc = '[{"n": 100}, {"n": 1E2}, {"n": 100.0}, {"n": 12345678901234567890}, {"n": -0}, {"n": 0.1}]';
    expect(paths(doc, '$[?@.n == 1e2]')).toEqual(['$[0]', '$[1]', '$[2]']);
    expect(paths(doc, '$[?@.n == 12345678901234567890]')).toEqual(['$[3]']);
    expect(paths(doc, '$[?@.n == 12345678901234567891]')).toEqual([]);
    expect(paths(doc, '$[?@.n > 12345678901234567889]')).toEqual(['$[3]']);
    expect(paths(doc, '$[?@.n == 0]')).toEqual(['$[4]']);
    expect(paths(doc, '$[?@.n < 0.10000000000000001]')).toEqual(['$[4]', '$[5]']);
    expect(paths(doc, '$[?@.n >= -1.5e-3 && @.n < 1]')).toEqual(['$[4]', '$[5]']);
  });

  it('compares strings by code point, and equal strings whatever their escapes', () => {
    // U+10000 (a surrogate pair) sorts after U+FFFF, though its first UTF-16 unit is lower.
    const doc = '["\\uFFFF", "\\uD800\\uDC00", "a", "\\u0061"]';
    expect(values(doc, "$[?@ > '\\uFFFF']")).toEqual(['\u{10000}']);
    expect(paths(doc, "$[?@ == 'a']")).toEqual(['$[2]', '$[3]']);
  });

  it('compares arrays and objects deeply, ignoring member order', () => {
    const doc = '[{"a": [1, 2], "b": [1, 2]}, {"a": [1, 2], "b": [2, 1]}, {"a": {"x": 1, "y": [true]}, "b": {"y": [true], "x": 1.0}}]';
    expect(paths(doc, '$[?@.a == @.b]')).toEqual(['$[0]', '$[2]']);
  });

  it('never coerces types', () => {
    const doc = '[0, false, null, "", "0", [], {}]';
    expect(paths(doc, '$[?@ == 0]')).toEqual(['$[0]']);
    expect(paths(doc, '$[?@ == false]')).toEqual(['$[1]']);
    expect(paths(doc, '$[?@ == null]')).toEqual(['$[2]']);
    expect(paths(doc, '$[?@ == ""]')).toEqual(['$[3]']);
    expect(paths(doc, '$[?@ < 1]')).toEqual(['$[0]']);
  });
});

describe('functions (RFC 9535 §2.4)', () => {
  it('length() of strings (in code points), arrays and objects; Nothing otherwise', () => {
    const doc = '["abc", "\\uD83D\\uDE00x", [1, 2, 3], {"a": 1, "b": 2, "c": 3}, 3, true, null]';
    expect(paths(doc, '$[?length(@) == 3]')).toEqual(['$[0]', '$[2]', '$[3]']);
    expect(paths(doc, '$[?length(@) == 2]')).toEqual(['$[1]']);
    expect(paths(doc, '$[?length(@.x) == length(@.y)]')).toHaveLength(7); // Nothing == Nothing
    expect(paths('[{"authors": ["a", "b", "c", "d", "e"]}, {"authors": ["a"]}]', '$[?length(@.authors) >= 5]')).toEqual(['$[0]']);
  });

  it('count() counts the nodes', () => {
    const doc = '[{"a": [1, 2]}, {"a": [1]}, {"b": 1, "c": 2}]';
    expect(paths(doc, '$[?count(@.a[*]) == 2]')).toEqual(['$[0]']);
    expect(paths(doc, '$[?count(@.*) == 2]')).toEqual(['$[2]']);
    expect(paths(doc, '$[?count(@..*) > 2]')).toEqual(['$[0]']);
  });

  it('value() is the one node, else Nothing', () => {
    const doc = '[{"color": "red"}, {"x": {"color": "red"}}, {"a": {"color": "red"}, "b": {"color": "red"}}]';
    expect(paths(doc, '$[?value(@..color) == "red"]')).toEqual(['$[0]', '$[1]']);
  });

  it('match() covers the whole string, search() any part', () => {
    const doc = '[{"date": "1974-05-11"}, {"date": "1974-05-1"}, {"date": "x1974-05-11"}]';
    expect(paths(doc, '$[?match(@.date, "1974-05-..")]')).toEqual(['$[0]']);
    expect(paths(doc, '$[?search(@.date, "1974-05-..")]')).toEqual(['$[0]', '$[2]']);
    const authors = '[{"author": "Bob"}, {"author": "Robert"}, {"author": "bob"}]';
    expect(paths(authors, '$[?search(@.author, "[BR]ob")]')).toEqual(['$[0]', '$[1]']);
  });

  it('match() and search() are false for non-strings and for invalid patterns', () => {
    const doc = '["a", 1, true, null, [], {}]';
    expect(paths(doc, "$[?match(@, 'a')]")).toEqual(['$[0]']);
    expect(paths(doc, '$[?match(@, 1)]')).toEqual([]);
    expect(paths(doc, "$[?match(@, '[')]")).toEqual([]);
    expect(paths(doc, "$[?search(@, '\\\\d')]")).toEqual([]);
    expect(paths(doc, "$[?!match(@, 'a')]")).toEqual(['$[1]', '$[2]', '$[3]', '$[4]', '$[5]']);
  });

  it('takes the pattern from the document', () => {
    const doc = '{"regex": "b.?b", "values": ["abc", "bcd", "bab", "bba", "bbab", "b", true, [], {}]}';
    expect(values(doc, '$.values[?match(@, $.regex)]')).toEqual(['bab']);
    expect(values(doc, '$.values[?search(@, $.regex)]')).toEqual(['bab', 'bba', 'bbab']);
  });

  it('nests functions', () => {
    const doc = '{"c": "cd", "values": [{"a": "ab"}, {"a": "d"}]}';
    expect(values(doc, '$.values[?length(@.a) == length(value($..c))]')).toEqual([{ a: 'ab' }]);
  });
});

describe('segments (RFC 9535 §2.5)', () => {
  it('child segments with several selectors', () => {
    const json = '["a", "b", "c", "d", "e", "f", "g"]';
    expect(values(json, '$[0, 3]')).toEqual(['a', 'd']);
    expect(values(json, '$[0:2, 5]')).toEqual(['a', 'b', 'f']);
    expect(values(json, '$[0, 0]')).toEqual(['a', 'a']);
  });

  const json = '{"o": {"j": 1, "k": 2}, "a": [5, 3, [{"j": 4}, {"k": 6}]]}';

  it('descendant segments', () => {
    expect(run(json, '$..j')).toEqual([
      ["$['o']['j']", '1'],
      ["$['a'][2][0]['j']", '4'],
    ]);
    expect(run(json, '$..[0]')).toEqual([
      ["$['a'][0]", '5'],
      ["$['a'][2][0]", '{"j":4}'],
    ]);
    expect(values(json, '$..o')).toEqual([{ j: 1, k: 2 }]);
    expect(values(json, '$.o..[*, *]')).toEqual([1, 2, 1, 2]);
    expect(values(json, '$.a..[0, 1]')).toEqual([5, 3, { j: 4 }, { k: 6 }]);
  });

  it('$..[*] and $..* in the RFC’s order', () => {
    const expected = [
      "$['o']",
      "$['a']",
      "$['o']['j']",
      "$['o']['k']",
      "$['a'][0]",
      "$['a'][1]",
      "$['a'][2]",
      "$['a'][2][0]",
      "$['a'][2][1]",
      "$['a'][2][0]['j']",
      "$['a'][2][1]['k']",
    ];
    expect(paths(json, '$..[*]')).toEqual(expected);
    expect(paths(json, '$..*')).toEqual(expected);
  });

  it('whitespace between segments', () => {
    expect(values(json, '$ .o .j')).toEqual([1]);
    expect(values(json, '$.a [0]')).toEqual([5]);
  });
});

describe('null semantics (RFC 9535 §2.6)', () => {
  const json = '{"a": null, "b": [null], "c": [{}], "null": 1}';
  it.each([
    ['$.a', ['null']],
    ['$.a[0]', []],
    ['$.a.d', []],
    ['$.b[0]', ['null']],
    ['$.b[*]', ['null']],
    ['$.b[?@]', ['null']],
    ['$.b[?@==null]', ['null']],
    ['$.c[?@.d==null]', []],
    ['$.null', ['1']],
  ])('%s', (query, expected) => {
    expect(run(json, query).map(([, v]) => v)).toEqual(expected);
  });
});

describe('normalized paths (RFC 9535 §2.7)', () => {
  it('writes names in single quotes with the RFC’s escapes', () => {
    const json = '{"\\u000B": 1, "\\u0061": 2, "it\'s": 3, "back\\\\slash": 4, "tab\\t\\b\\f\\n\\r": 5, "\\u001f": 6, "ü😀": 7}';
    expect(paths(json, '$["\\u000B"]')).toEqual(["$['\\u000b']"]);
    expect(paths(json, '$["\\u0061"]')).toEqual(["$['a']"]);
    expect(paths(json, '$.*')).toEqual([
      "$['\\u000b']",
      "$['a']",
      "$['it\\'s']",
      "$['back\\\\slash']",
      "$['tab\\t\\b\\f\\n\\r']",
      "$['\\u001f']",
      "$['ü😀']",
    ]);
  });

  it('writes the actual index', () => {
    expect(paths('[1, 2, 3, 4, 5]', '$[-3]')).toEqual(['$[2]']);
    expect(paths('{"a": {"b": [0, 1]}}', '$.a.b[1:2]')).toEqual(["$['a']['b'][1]"]);
  });
});

describe('compliance suite (a representative subset)', () => {
  it.each<[string, string, unknown[]]>([
    ['$', '{"a": 1}', [{ a: 1 }]],
    ["$['a',1]", '[1, 2]', [2]],
    ["$..['a','d']", '[{"a": "b", "d": "e"}, {"a": "c", "d": "f"}]', ['b', 'e', 'c', 'f']],
    ['$[?@[?@>1]]', '[[0], [0, 1], [0, 1, 2], 42]', [[0, 1, 2]]],
    ['$[?@.a == 1]', '{"a": 1}', []],
    ['$[?@.a,?@.b]', '[{"a": "b", "d": "e"}, {"b": "c", "d": "f"}]', [{ a: 'b', d: 'e' }, { b: 'c', d: 'f' }]],
    ['$[?@.a==null]', '[{"d": "e"}, {"a": null, "d": "f"}]', [{ a: null, d: 'f' }]],
    ["$[?@.a=='b'&&@.b=='c']", '[{"a": "b", "b": "c"}, {"a": "b"}]', [{ a: 'b', b: 'c' }]],
    ['$[?length(1)>=2]', '[1]', []],
    ['$[?length(value(@.a))>0]', '[{"a": "ab"}, {"a": []}]', [{ a: 'ab' }]],
    ['$[?count(@.a)>1]', '[{"a": 1}]', []],
    ["$[?match(@, '\\\\p{Lu}')]", '["ж", "Ж", "1", "жЖ", true, [], {}]', ['Ж']],
    ["$[?match(@, '\\\\P{Lu}')]", '["ж", "Ж", "1", "жЖ", true, [], {}]', ['ж', '1']],
    ["$[?match(@, 'a.b')]", '["a\\uD800\\uDD01b", "ab", "1", true, [], {}]', ['a\u{10101}b']],
    ["$[?match(@, '.')]", '["\\u2028", "\\r", "\\n", true, [], {}]', ['\u2028']],
    ["$[?match(@, '.')]", '["\\u2029", "\\r", "\\n", true, [], {}]', ['\u2029']],
    ["$[?match(@, 'a[.b]c')]", '["abc", "a.c", "axc"]', ['abc', 'a.c']],
    ["$[?match(@, 'a\\\\.c')]", '["abc", "a.c", "axc"]', ['a.c']],
    ["$[?match(@, 'a\\\\[.c')]", '["abc", "a.c", "a[bc"]', ['a[bc']],
    ["$[?match(@, 'a[\\\\].]c')]", '["abc", "a.c", "a]c"]', ['a.c', 'a]c']],
    ["$[?match(@, '^ab.*')]", '["abc", "axc", "ab", "xab"]', ['abc', 'ab']],
    ["$[?match(@, '.*bc$')]", '["abc", "axc", "ab", "xab"]', ['abc']],
    ["$[?search(@, 'b')]", '["abc", "axc", "ab", "xab"]', ['abc', 'ab', 'xab']],
    ["$[?search(@.a, 'a.*')]", '[{"a": "the end is ab"}, {"a": "bc"}]', [{ a: 'the end is ab' }]],
    ['$[?@.a==1E2]', '[{"a": 100}, {"a": 1}]', [{ a: 100 }]],
    ['$[?@.a==-0]', '[{"a": 0}, {"a": 1}]', [{ a: 0 }]],
    ['$[?@.a<"c"]', '[{"a": "b"}, {"a": "c"}, {"a": "d"}, {"a": 1}]', [{ a: 'b' }]],
    ['$.a[?@.b]', '{"a": {"x": {"b": 1}, "y": {"c": 2}}}', [{ b: 1 }]],
    ['$["\\uD834\\uDD1E"]', '{"𝄞": "A"}', ['A']],
    ["$['\\'']", '{"\'": "A"}', ['A']],
    ['$[1:3]', '{":": 1}', []],
    ['$[0]', '"a"', []],
  ])('%s on %s', (query, json, expected) => {
    expect(values(json, query)).toEqual(expected);
  });
});

describe('limits', () => {
  it('stops a nodelist past the limit', () => {
    const doc = parseJson('[1, 2, 3, 4]');
    const q = parseQuery('$[*]');
    if (!doc.ok || !q.ok) throw new Error('setup');
    expect(() => evaluateQuery(q.query, doc.value, 3)).toThrow(TooMany);
    expect(evaluateQuery(q.query, doc.value, 4)).toHaveLength(4);
  });

  it('walks a deep document without overflowing the stack', () => {
    const deep = '['.repeat(1500) + '1' + ']'.repeat(1500);
    expect(values(deep, '$..[0]')).toHaveLength(1500);
  });

  it('reads a big object’s members through a map', () => {
    const members = Array.from({ length: 50 }, (_, k) => `"k${k}": ${k}`).join(', ');
    expect(values(`{${members}, "k7": "last"}`, '$.k7')).toEqual(['last']);
    expect(values(`[{${members}}]`, '$[?length(@) == 50]')).toHaveLength(1);
  });
});
