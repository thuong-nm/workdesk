// Escaping text for a string literal, a CSV field, XML, a regular expression or \u escapes, and back. Unescaping is
// strict about escapes (a malformed one is an error, with where it is) and lenient about the rest of the text.

export type EscapeFormat = 'json' | 'js' | 'csv' | 'sql' | 'xml' | 'regex' | 'unicode';
export const FORMATS: readonly EscapeFormat[] = ['json', 'js', 'csv', 'sql', 'xml', 'regex', 'unicode'];

/** The quote a JavaScript string is written in. */
export type Quote = 'single' | 'double' | 'backtick';
const QUOTE_CHAR: Record<Quote, string> = { single: "'", double: '"', backtick: '`' };

/** `\uXXXX` (UTF-16, astral characters as a surrogate pair) or `\u{…}` (one escape per code point). */
export type UnicodeStyle = 'u4' | 'braces';

export interface EscapeOptions {
  format: EscapeFormat;
  quote: Quote;
  unicode: UnicodeStyle;
  /** Escaping JSON, JavaScript or SQL: put the quotes around the result too. */
  wrap: boolean;
}

/** The formats whose escaped text can go between quotes (the "with the quotes" option). */
export const QUOTED: ReadonlySet<EscapeFormat> = new Set(['json', 'js', 'sql']);

const hex = (n: number, width: number) => n.toString(16).padStart(width, '0');

function escapeJs(text: string, quote: Quote): string {
  const q = QUOTE_CHAR[quote];
  let out = '';
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    const code = c.charCodeAt(0);
    if (c === '\\') out += '\\\\';
    else if (c === q) out += `\\${c}`;
    else if (quote === 'backtick' && c === '$' && text[i + 1] === '{') out += '\\$';
    else if (c === '\n') out += '\\n';
    else if (c === '\r') out += '\\r';
    else if (c === '\t') out += '\\t';
    else if (c === '\b') out += '\\b';
    else if (c === '\f') out += '\\f';
    else if (c === '\v') out += '\\v';
    // `\0` before a digit would read as an octal escape.
    else if (code === 0) out += /[0-9]/.test(text[i + 1] ?? '') ? '\\x00' : '\\0';
    else if (code < 0x20 || code === 0x7f) out += `\\x${hex(code, 2)}`;
    else if (code === 0x2028 || code === 0x2029) out += `\\u${hex(code, 4)}`;
    else if (code >= 0xd800 && code <= 0xdfff) {
      // A surrogate pair is one character and stays; a lone half can't be written as text.
      const next = text.charCodeAt(i + 1);
      if (code <= 0xdbff && next >= 0xdc00 && next <= 0xdfff) {
        out += c + text[i + 1];
        i++;
      } else out += `\\u${hex(code, 4)}`;
    } else out += c;
  }
  return out;
}

function escapeUnicode(text: string, style: UnicodeStyle): string {
  let out = '';
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code < 0x80) out += text[i];
    else if (style === 'u4') out += `\\u${hex(code, 4)}`;
    else {
      const cp = text.codePointAt(i)!;
      out += `\\u{${cp.toString(16)}}`;
      if (cp > 0xffff) i++;
    }
  }
  return out;
}

const XML_ESCAPES: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&apos;' };

/** `text` escaped for `options.format`. Every text can be escaped. */
export function escapeText(text: string, { format, quote, unicode, wrap }: EscapeOptions): string {
  switch (format) {
    case 'json': {
      const body = JSON.stringify(text).slice(1, -1);
      return wrap ? `"${body}"` : body;
    }
    case 'js': {
      const body = escapeJs(text, quote);
      return wrap ? QUOTE_CHAR[quote] + body + QUOTE_CHAR[quote] : body;
    }
    case 'csv':
      // Quoted only when it must be: a separator (comma, or the semicolon and tab other locales use), a quote, a
      // line break, or spaces at either end that a reader could trim.
      return /[",;\t\r\n]|^\s|\s$/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
    case 'sql': {
      const body = text.replace(/'/g, "''");
      return wrap ? `'${body}'` : body;
    }
    case 'xml':
      return text.replace(/[&<>"']/g, (c) => XML_ESCAPES[c]);
    case 'regex':
      // The syntax characters and `/`: each is a valid escape with or without the `u` / `v` flag.
      return text.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&');
    case 'unicode':
      return escapeUnicode(text, unicode);
  }
}

export type UnescapeErrorCode =
  /** The text ends with a backslash that escapes nothing. */
  | 'loneBackslash'
  /** A backslash escape the format doesn't have (JSON `\x`, regex `\a`). */
  | 'badEscape'
  /** `\u` without its 4 hex digits (or, where allowed, `{hex}`). */
  | 'badUnicode'
  /** `\x` without its 2 hex digits. */
  | 'badHex'
  /** An escape or a numeric entity for a code point past U+10FFFF, a surrogate or NUL (XML). */
  | 'badCodePoint'
  /** An octal escape (`\12`), which strict JavaScript, templates and `u` regexes refuse. */
  | 'octal'
  /** A regex escape that stands for a class or a back-reference (`\d`, `\b`, `\1`), not a character. */
  | 'regexClass'
  /** SQL: a single quote that isn't doubled. */
  | 'loneQuote'
  /** CSV: a quoted field without its closing quote. */
  | 'unclosedQuote'
  /** CSV: text after the closing quote. */
  | 'afterQuote'
  /** XML: a named entity that isn't one of XML's five. */
  | 'unknownEntity'
  /** XML: an entity without its `;`. */
  | 'entityNoSemicolon'
  /** XML: `&#` or `&#x` without digits. */
  | 'badCharRef';

export interface UnescapeError {
  code: UnescapeErrorCode;
  /** Offset in the text as given. */
  index: number;
  /** The text at fault (`\x4`, `&nbsp;`, `'`). */
  found: string;
}

export type UnescapeResult = { ok: true; text: string } | { ok: false; error: UnescapeError };

class Fail extends Error {
  constructor(
    readonly code: UnescapeErrorCode,
    readonly at: number,
    readonly found: string,
  ) {
    super(code);
  }
}

const HEX = /^[0-9a-fA-F]+$/;

/** Whether the character at `at` follows an odd number of backslashes. */
function escaped(text: string, at: number): boolean {
  let n = 0;
  for (let i = at - 1; i >= 0 && text[i] === '\\'; i--) n++;
  return n % 2 === 1;
}

/**
 * The text between the quotes when the whole `text` is a quoted literal (`"…"` for JSON, the chosen quote for
 * JavaScript), with the offset of its first character; otherwise `text` itself.
 */
function unquote(text: string, q: string): [body: string, base: number] {
  if (text.length >= 2 && text[0] === q && text[text.length - 1] === q && !escaped(text, text.length - 1)) {
    return [text.slice(1, -1), 1];
  }
  return [text, 0];
}

/** `\u` at `at`: 4 hex digits, or `{hex}` when `braces` is allowed. Returns the text and where the escape ends. */
function readU(text: string, at: number, base: number, braces: boolean): [string, number] {
  if (braces && text[at + 2] === '{') {
    const close = text.indexOf('}', at + 3);
    const digits = close < 0 ? '' : text.slice(at + 3, close);
    if (!HEX.test(digits)) throw new Fail('badUnicode', base + at, close < 0 || close - at > 12 ? text.slice(at, at + 3) : text.slice(at, close + 1));
    const cp = parseInt(digits, 16);
    if (cp > 0x10ffff) throw new Fail('badCodePoint', base + at, text.slice(at, close + 1));
    return [String.fromCodePoint(cp), close + 1];
  }
  const digits = text.slice(at + 2, at + 6);
  if (digits.length < 4 || !HEX.test(digits)) throw new Fail('badUnicode', base + at, cutShort(text, at, 6));
  return [String.fromCharCode(parseInt(digits, 16)), at + 6];
}

/** The escape at `at` as far as it looks like one (for messages): up to `max` characters, stopping at a space. */
function cutShort(text: string, at: number, max: number): string {
  const m = /^\\.[0-9a-zA-Z{}]*/s.exec(text.slice(at, at + max));
  return m ? m[0] : text.slice(at, at + 2);
}

function readX(text: string, at: number, base: number): [string, number] {
  const digits = text.slice(at + 2, at + 4);
  if (digits.length < 2 || !HEX.test(digits)) throw new Fail('badHex', base + at, cutShort(text, at, 4));
  return [String.fromCharCode(parseInt(digits, 16)), at + 4];
}

const SIMPLE: Record<string, string> = { n: '\n', r: '\r', t: '\t', b: '\b', f: '\f', v: '\v' };

/** Reads backslash escapes: `escape(text, i)` handles the backslash at `i` and returns what it means and where it ends. */
function unbackslash(text: string, escape: (at: number) => [string, number]): string {
  const out: string[] = [];
  let i = 0;
  for (let b = text.indexOf('\\'); b >= 0; b = text.indexOf('\\', i)) {
    out.push(text.slice(i, b));
    const [s, end] = escape(b);
    out.push(s);
    i = end;
  }
  out.push(text.slice(i));
  return out.join('');
}

function unescapeJson(input: string): string {
  const [text, base] = unquote(input, '"');
  return unbackslash(text, (at) => {
    const e = text[at + 1];
    if (e === undefined) throw new Fail('loneBackslash', base + at, '\\');
    if (e === 'u') return readU(text, at, base, false);
    if (e === '"' || e === '\\' || e === '/') return [e, at + 2];
    if (e !== 'v' && SIMPLE[e] !== undefined) return [SIMPLE[e], at + 2];
    throw new Fail('badEscape', base + at, `\\${String.fromCodePoint(text.codePointAt(at + 1)!)}`);
  });
}

function unescapeJs(input: string, quote: Quote): string {
  const [text, base] = unquote(input, QUOTE_CHAR[quote]);
  return unbackslash(text, (at) => {
    const e = text[at + 1];
    if (e === undefined) throw new Fail('loneBackslash', base + at, '\\');
    if (SIMPLE[e] !== undefined) return [SIMPLE[e], at + 2];
    if (e === 'u') return readU(text, at, base, true);
    if (e === 'x') return readX(text, at, base);
    if (e === '0' && !/[0-9]/.test(text[at + 2] ?? '')) return ['\0', at + 2];
    if (e >= '0' && e <= '9') throw new Fail('octal', base + at, /^\\[0-9]+/.exec(text.slice(at))![0]);
    // A backslash before a line break continues the string on the next line.
    if (e === '\r') return ['', text[at + 2] === '\n' ? at + 3 : at + 2];
    if (e === '\n' || e === '\u2028' || e === '\u2029') return ['', at + 2];
    // Any other character stands for itself: \' \" \` \$ \\ …
    return [e, at + 2];
  });
}

const REGEX_LITERAL = new Set('^$\\.*+?()[]{}|/-');
const REGEX_CLASSES = new Set('dDwWsSbBpPk123456789');

function unescapeRegex(text: string): string {
  return unbackslash(text, (at) => {
    const e = text[at + 1];
    if (e === undefined) throw new Fail('loneBackslash', at, '\\');
    if (REGEX_LITERAL.has(e)) return [e, at + 2];
    if (e !== 'b' && SIMPLE[e] !== undefined) return [SIMPLE[e], at + 2];
    if (e === '0' && !/[0-9]/.test(text[at + 2] ?? '')) return ['\0', at + 2];
    if (e === 'x') return readX(text, at, 0);
    if (e === 'u') return readU(text, at, 0, true);
    if (e === 'c' && /[a-zA-Z]/.test(text[at + 2] ?? '')) return [String.fromCharCode(text.charCodeAt(at + 2) % 32), at + 3];
    if (e === '0') throw new Fail('octal', at, /^\\[0-9]+/.exec(text.slice(at))![0]);
    if (REGEX_CLASSES.has(e)) {
      const found = /^\\[pPk](?:\{[^}]*\}|<[^>]*>)|^\\[0-9]+|^\\./.exec(text.slice(at))![0];
      throw new Fail('regexClass', at, found);
    }
    if (/[a-zA-Z]/.test(e)) throw new Fail('badEscape', at, `\\${e}`);
    // Any other punctuation escaped stands for itself.
    return [String.fromCodePoint(text.codePointAt(at + 1)!), at + 1 + (text.codePointAt(at + 1)! > 0xffff ? 2 : 1)];
  });
}

function unescapeUnicode(text: string): string {
  return unbackslash(text, (at) => {
    const e = text[at + 1];
    if (e === 'u') return readU(text, at, 0, true);
    if (e === 'U') {
      const digits = text.slice(at + 2, at + 10);
      if (digits.length < 8 || !HEX.test(digits)) throw new Fail('badUnicode', at, cutShort(text, at, 10));
      const cp = parseInt(digits, 16);
      if (cp > 0x10ffff) throw new Fail('badCodePoint', at, text.slice(at, at + 10));
      return [String.fromCodePoint(cp), at + 10];
    }
    // Only \u escapes are read; any other backslash (an escaped one included) is kept as it is.
    return [text.slice(at, at + 2), Math.min(at + 2, text.length)];
  });
}

function unescapeCsv(text: string): string {
  const start = text.search(/\S/);
  if (start < 0 || text[start] !== '"') return text;
  const out: string[] = [];
  let i = start + 1;
  for (;;) {
    const q = text.indexOf('"', i);
    if (q < 0) throw new Fail('unclosedQuote', start, '"');
    out.push(text.slice(i, q));
    if (text[q + 1] === '"') {
      out.push('"');
      i = q + 2;
      continue;
    }
    const after = text.slice(q + 1).search(/\S/);
    if (after >= 0) {
      const at = q + 1 + after;
      throw new Fail('afterQuote', at, String.fromCodePoint(text.codePointAt(at)!));
    }
    return out.join('');
  }
}

function unescapeSql(input: string): string {
  // A literal starts with an odd run of quotes ('it''s'); escaped text starts with none or a doubled one (''a'').
  const lead = /^'*/.exec(input)![0].length;
  const [text, base] = lead % 2 === 1 && input.length >= 2 && input.endsWith("'") ? [input.slice(1, -1), 1] : [input, 0];
  const out: string[] = [];
  let i = 0;
  for (let q = text.indexOf("'"); q >= 0; q = text.indexOf("'", i)) {
    if (text[q + 1] !== "'") throw new Fail('loneQuote', base + q, "'");
    out.push(text.slice(i, q), "'");
    i = q + 2;
  }
  out.push(text.slice(i));
  return out.join('');
}

const XML_NAMED = new Map([
  ['amp', '&'],
  ['lt', '<'],
  ['gt', '>'],
  ['quot', '"'],
  ['apos', "'"],
]);
const CHAR_REF = /&#(?:([xX])([0-9a-fA-F]*)|([0-9]*))(;?)/y;
const NAMED_REF = /&([A-Za-z_:][\w.:-]*)(;?)/y;

function unescapeXml(text: string): string {
  const out: string[] = [];
  let i = 0;
  for (let a = text.indexOf('&'); a >= 0; a = text.indexOf('&', i)) {
    out.push(text.slice(i, a));
    CHAR_REF.lastIndex = a;
    NAMED_REF.lastIndex = a;
    const num = CHAR_REF.exec(text);
    const named = num ? null : NAMED_REF.exec(text);
    if (num) {
      const digits = num[1] ? num[2] : num[3];
      if (!digits) throw new Fail('badCharRef', a, num[0]);
      if (!num[4]) throw new Fail('entityNoSemicolon', a, num[0]);
      const cp = digits.length > 8 ? Infinity : parseInt(digits, num[1] ? 16 : 10);
      if (cp === 0 || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) throw new Fail('badCodePoint', a, num[0]);
      out.push(String.fromCodePoint(cp));
      i = a + num[0].length;
    } else if (named) {
      if (!named[2]) throw new Fail('entityNoSemicolon', a, named[0]);
      const c = XML_NAMED.get(named[1]);
      if (c === undefined) throw new Fail('unknownEntity', a, named[0]);
      out.push(c);
      i = a + named[0].length;
    } else {
      // A bare & (followed by a space, say) is left as it is.
      out.push('&');
      i = a + 1;
    }
  }
  out.push(text.slice(i));
  return out.join('');
}

/** The text `text` stands for in `options.format`, or what is wrong with it and where. */
export function unescapeText(text: string, { format, quote }: EscapeOptions): UnescapeResult {
  try {
    switch (format) {
      case 'json':
        return { ok: true, text: unescapeJson(text) };
      case 'js':
        return { ok: true, text: unescapeJs(text, quote) };
      case 'csv':
        return { ok: true, text: unescapeCsv(text) };
      case 'sql':
        return { ok: true, text: unescapeSql(text) };
      case 'xml':
        return { ok: true, text: unescapeXml(text) };
      case 'regex':
        return { ok: true, text: unescapeRegex(text) };
      case 'unicode':
        return { ok: true, text: unescapeUnicode(text) };
    }
  } catch (e) {
    if (!(e instanceof Fail)) throw e;
    return { ok: false, error: { code: e.code, index: e.at, found: e.found } };
  }
}
