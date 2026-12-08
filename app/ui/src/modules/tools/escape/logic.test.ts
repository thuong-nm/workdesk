import { describe, expect, it } from 'vitest';
import { escapeText, FORMATS, unescapeText, type EscapeFormat, type EscapeOptions } from './logic';

const opts = (format: EscapeFormat, more: Partial<EscapeOptions> = {}): EscapeOptions => ({ format, quote: 'double', unicode: 'u4', wrap: false, ...more });
const esc = (text: string, format: EscapeFormat, more?: Partial<EscapeOptions>) => escapeText(text, opts(format, more));
const unesc = (text: string, format: EscapeFormat, more?: Partial<EscapeOptions>) => {
  const r = unescapeText(text, opts(format, more));
  if (!r.ok) throw new Error(`${r.error.code} at ${r.error.index}: ${r.error.found}`);
  return r.text;
};
const errorOf = (text: string, format: EscapeFormat, more?: Partial<EscapeOptions>) => {
  const r = unescapeText(text, opts(format, more));
  if (r.ok) throw new Error(`unescaped to ${r.text}`);
  return r.error;
};

const SAMPLE = 'Tên: "Nguyễn", it\'s 50% off\n\tC:\\temp\\a.txt <b>&</b> (1+1)*2? ${x} 你好 \u{1F600}\u2028\0end';

describe('escaping', () => {
  it('writes JSON string content, with the quotes when asked', () => {
    expect(esc('a"b\\c\n\t\u0001é', 'json')).toBe('a\\"b\\\\c\\n\\t\\u0001é');
    expect(esc('x', 'json', { wrap: true })).toBe('"x"');
  });

  it('writes a JavaScript string for the chosen quote', () => {
    expect(esc(`it's "x" \`y\` \${z}`, 'js', { quote: 'single' })).toBe(`it\\'s "x" \`y\` \${z}`);
    expect(esc(`it's "x"`, 'js', { quote: 'double', wrap: true })).toBe(`"it's \\"x\\""`);
    expect(esc('`a` ${b} $c', 'js', { quote: 'backtick' })).toBe('\\`a\\` \\${b} $c');
    expect(esc('\0\0' + '1\u2028\u007f\v', 'js')).toBe('\\0\\x001\\u2028\\x7f\\v');
    expect(esc('\u{1F600}\ud800', 'js')).toBe('\u{1F600}\\ud800');
  });

  it('quotes a CSV field only when it must', () => {
    expect(esc('plain text', 'csv')).toBe('plain text');
    expect(esc('a,b', 'csv')).toBe('"a,b"');
    expect(esc('say "hi"', 'csv')).toBe('"say ""hi"""');
    expect(esc('two\nlines', 'csv')).toBe('"two\nlines"');
    expect(esc(' padded', 'csv')).toBe('" padded"');
    expect(esc('', 'csv')).toBe('');
  });

  it('doubles SQL quotes and escapes XML, regex and Unicode', () => {
    expect(esc("it's", 'sql')).toBe("it''s");
    expect(esc("it's", 'sql', { wrap: true })).toBe("'it''s'");
    expect(esc(`<a href="x">Tom & 'J'</a>`, 'xml')).toBe('&lt;a href=&quot;x&quot;&gt;Tom &amp; &apos;J&apos;&lt;/a&gt;');
    expect(esc('a.b*c+(d)?[e]{f}|^$\\/-', 'regex')).toBe('a\\.b\\*c\\+\\(d\\)\\?\\[e\\]\\{f\\}\\|\\^\\$\\\\\\/-');
    expect(new RegExp(esc('a.b*c+(d)?[e]{f}|^$\\/', 'regex'), 'u').test('a.b*c+(d)?[e]{f}|^$\\/')).toBe(true);
    expect(esc('café 你 \u{1F600}', 'unicode')).toBe('caf\\u00e9 \\u4f60 \\ud83d\\ude00');
    expect(esc('café \u{1F600}', 'unicode', { unicode: 'braces' })).toBe('caf\\u{e9} \\u{1f600}');
  });

  it('round-trips through unescaping in every format', () => {
    for (const format of FORMATS) {
      for (const more of [{}, { wrap: true }, { quote: 'single' as const }, { quote: 'backtick' as const, wrap: true }, { unicode: 'braces' as const }]) {
        expect(unesc(esc(SAMPLE, format, more), format, more), `${format} ${JSON.stringify(more)}`).toBe(SAMPLE);
      }
    }
  });
});

describe('unescaping', () => {
  it('reads JSON and JavaScript escapes, with or without the quotes around', () => {
    expect(unesc('"a\\"b\\u00e9\\/"', 'json')).toBe('a"bé/');
    expect(unesc('\\ud83d\\ude00', 'json')).toBe('\u{1F600}');
    expect(unesc("'it\\'s'", 'js', { quote: 'single' })).toBe("it's");
    expect(unesc('\\x41\\u{1F600}\\a\\0\\\nnext', 'js')).toBe('A\u{1F600}a\0next');
  });

  it('reads CSV fields, SQL text, XML entities, regex and Unicode escapes', () => {
    expect(unesc('"say ""hi"", ok"', 'csv')).toBe('say "hi", ok');
    expect(unesc('not quoted', 'csv')).toBe('not quoted');
    expect(unesc("'it''s'", 'sql')).toBe("it's");
    expect(unesc("''quoted''", 'sql')).toBe("'quoted'");
    expect(unesc('&lt;&#233;&#xE9;&gt; AT & T', 'xml')).toBe('<éé> AT & T');
    expect(unesc('a\\.b\\-c\\x41\\u{e9}\\cJ\\#', 'regex')).toBe('a.b-cAé\n#');
    expect(unesc('caf\\u00e9 \\U0001F600 \\u{4f60} \\\\u0041 \\n', 'unicode')).toBe('café \u{1F600} 你 \\\\u0041 \\n');
  });

  it('says which escape is wrong and where', () => {
    expect(errorOf('ab\\', 'json')).toEqual({ code: 'loneBackslash', index: 2, found: '\\' });
    expect(errorOf('"a\\x41"', 'json')).toEqual({ code: 'badEscape', index: 2, found: '\\x' });
    expect(errorOf('\\u12 x', 'json')).toEqual({ code: 'badUnicode', index: 0, found: '\\u12' });
    expect(errorOf('\\u{41}', 'json')).toMatchObject({ code: 'badUnicode' });
    expect(errorOf('ok \\x4', 'js')).toEqual({ code: 'badHex', index: 3, found: '\\x4' });
    expect(errorOf('\\u{110000}', 'js')).toMatchObject({ code: 'badCodePoint', found: '\\u{110000}' });
    expect(errorOf('\\12', 'js')).toEqual({ code: 'octal', index: 0, found: '\\12' });
    expect(errorOf('a\\d+', 'regex')).toEqual({ code: 'regexClass', index: 1, found: '\\d' });
    expect(errorOf('\\p{L}', 'regex')).toMatchObject({ code: 'regexClass', found: '\\p{L}' });
    expect(errorOf('\\z', 'regex')).toMatchObject({ code: 'badEscape', found: '\\z' });
    expect(errorOf('"abc', 'csv')).toEqual({ code: 'unclosedQuote', index: 0, found: '"' });
    expect(errorOf('"a"b"', 'csv')).toEqual({ code: 'afterQuote', index: 3, found: 'b' });
    expect(errorOf("'it's'", 'sql')).toEqual({ code: 'loneQuote', index: 3, found: "'" });
    expect(errorOf('a &nbsp; b', 'xml')).toEqual({ code: 'unknownEntity', index: 2, found: '&nbsp;' });
    expect(errorOf('&constructor;', 'xml')).toMatchObject({ code: 'unknownEntity' });
    expect(errorOf('AT&T', 'xml')).toEqual({ code: 'entityNoSemicolon', index: 2, found: '&T' });
    expect(errorOf('&#x;', 'xml')).toMatchObject({ code: 'badCharRef' });
    expect(errorOf('&#0;', 'xml')).toMatchObject({ code: 'badCodePoint' });
    expect(errorOf('\\u00g1', 'unicode')).toMatchObject({ code: 'badUnicode', index: 0 });
  });
});
