// JSON formatting that keeps the text's own numbers and keys: the parser keeps every literal as written (a big
// integer stays exact, `1.0` stays `1.0`, escapes in strings are kept), and objects keep their keys in order, so
// formatting never changes what the JSON says. `JSON.parse` would round 12345678901234567890 and drop a duplicate key.
import { position } from '../lib/text';

export type JsonNode =
  | { kind: 'object'; entries: [key: string, value: JsonNode][] }
  | { kind: 'array'; items: JsonNode[] }
  /** A string (with its quotes and escapes as written), a number, `true`, `false` or `null`. */
  | { kind: 'literal'; raw: string };

/** Why the text is not JSON; the view words it (S.tool.jsonFormat.errors). */
export type JsonErrorCode =
  | 'empty'
  | 'unexpectedEnd'
  | 'unexpectedChar'
  | 'expectedValue'
  | 'expectedKey'
  | 'singleQuotes'
  | 'expectedColon'
  | 'expectedCommaOrEnd'
  | 'trailingComma'
  | 'comment'
  | 'badString'
  | 'badEscape'
  | 'badNumber'
  | 'trailingText'
  | 'tooDeep';

export interface JsonError {
  code: JsonErrorCode;
  /** 1-based line and column of the character at fault. */
  line: number;
  column: number;
  /** The character found there, when there is one. */
  found?: string;
  /** The bracket a comma or the end was expected for (`}` or `]`). */
  closer?: '}' | ']';
}

export type ParseResult = { ok: true; value: JsonNode } | { ok: false; error: JsonError };

/** Deeper than this is refused rather than risk the call stack. */
export const MAX_DEPTH = 2000;

class Fail extends Error {
  constructor(
    readonly code: JsonErrorCode,
    readonly at: number,
    readonly closer?: '}' | ']',
  ) {
    super(code);
  }
}

const isSpace = (c: string) => c === ' ' || c === '\n' || c === '\r' || c === '\t';
const NUMBER = /-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?/y;
const WORDS = ['true', 'false', 'null'];

/** Parses `text` as one JSON value, keeping literals as written. */
export function parseJson(text: string): ParseResult {
  let i = 0;
  const skip = () => {
    while (i < text.length && isSpace(text[i])) i++;
    if (text[i] === '/' && (text[i + 1] === '/' || text[i + 1] === '*')) throw new Fail('comment', i);
  };
  const string = (): string => {
    const start = i;
    i++; // the opening quote
    while (i < text.length) {
      const c = text[i];
      if (c === '"') {
        i++;
        return text.slice(start, i);
      }
      if (c === '\\') {
        const e = text[i + 1];
        if (e === 'u') {
          if (!/^[0-9a-fA-F]{4}$/.test(text.slice(i + 2, i + 6))) throw new Fail('badEscape', i);
          i += 6;
        } else if (e !== undefined && '"\\/bfnrt'.includes(e)) i += 2;
        else throw new Fail('badEscape', i);
        continue;
      }
      if (c < ' ') throw new Fail('badString', i);
      i++;
    }
    throw new Fail('unexpectedEnd', text.length);
  };
  const value = (depth: number): JsonNode => {
    skip();
    if (depth > MAX_DEPTH) throw new Fail('tooDeep', i);
    if (i >= text.length) throw new Fail('unexpectedEnd', i);
    const c = text[i];
    if (c === '{') {
      i++;
      const entries: [string, JsonNode][] = [];
      skip();
      if (text[i] === '}') {
        i++;
        return { kind: 'object', entries };
      }
      for (;;) {
        skip();
        if (i >= text.length) throw new Fail('unexpectedEnd', i);
        if (text[i] === '}' && entries.length > 0) throw new Fail('trailingComma', i);
        if (text[i] === "'") throw new Fail('singleQuotes', i);
        if (text[i] !== '"') throw new Fail('expectedKey', i);
        const key = string();
        skip();
        if (text[i] !== ':') throw new Fail(i >= text.length ? 'unexpectedEnd' : 'expectedColon', i);
        i++;
        entries.push([key, value(depth + 1)]);
        skip();
        if (text[i] === ',') {
          i++;
          continue;
        }
        if (text[i] === '}') {
          i++;
          return { kind: 'object', entries };
        }
        throw new Fail(i >= text.length ? 'unexpectedEnd' : 'expectedCommaOrEnd', i, '}');
      }
    }
    if (c === '[') {
      i++;
      const items: JsonNode[] = [];
      skip();
      if (text[i] === ']') {
        i++;
        return { kind: 'array', items };
      }
      for (;;) {
        skip();
        if (text[i] === ']' && items.length > 0) throw new Fail('trailingComma', i);
        items.push(value(depth + 1));
        skip();
        if (text[i] === ',') {
          i++;
          continue;
        }
        if (text[i] === ']') {
          i++;
          return { kind: 'array', items };
        }
        throw new Fail(i >= text.length ? 'unexpectedEnd' : 'expectedCommaOrEnd', i, ']');
      }
    }
    if (c === '"') return { kind: 'literal', raw: string() };
    if (c === "'") throw new Fail('singleQuotes', i);
    if (c === '-' || (c >= '0' && c <= '9')) {
      NUMBER.lastIndex = i;
      const m = NUMBER.exec(text);
      const end = m ? i + m[0].length : i;
      // A number must end where it seems to: "01", "1.", "1e", "-" and "0x10" are not JSON.
      if (!m || /[\w.+-]/.test(text[end] ?? '')) throw new Fail('badNumber', i);
      i = end;
      return { kind: 'literal', raw: m[0] };
    }
    for (const w of WORDS) {
      if (text.startsWith(w, i)) {
        i += w.length;
        return { kind: 'literal', raw: w };
      }
    }
    throw new Fail(c === '}' || c === ']' || c === ',' || c === ':' ? 'expectedValue' : 'unexpectedChar', i);
  };

  try {
    skip();
    if (i >= text.length) return { ok: false, error: { code: 'empty', line: 1, column: 1 } };
    const root = value(0);
    skip();
    if (i < text.length) throw new Fail('trailingText', i);
    return { ok: true, value: root };
  } catch (e) {
    if (!(e instanceof Fail)) throw e;
    const { line, column } = position(text, e.at);
    const found = e.at < text.length ? String.fromCodePoint(text.codePointAt(e.at)!) : undefined;
    return { ok: false, error: { code: e.code, line, column, found, closer: e.closer } };
  }
}

export type Indent = '2' | '4' | 'tab';

export interface FormatOptions {
  /** `null`: everything on one line, no spaces (minify). */
  indent: Indent | null;
  /** Keys in alphabetical order (by their text, as JSON.parse reads it), at every level. */
  sortKeys: boolean;
}

const keyText = (raw: string): string => {
  try {
    return JSON.parse(raw) as string;
  } catch {
    return raw;
  }
};

/** Writes `node` back as JSON. */
export function printJson(node: JsonNode, { indent, sortKeys }: FormatOptions): string {
  const unit = indent === null ? '' : indent === 'tab' ? '\t' : ' '.repeat(Number(indent));
  const out: string[] = [];
  const write = (n: JsonNode, pad: string) => {
    if (n.kind === 'literal') {
      out.push(n.raw);
      return;
    }
    const [open, close] = n.kind === 'object' ? ['{', '}'] : ['[', ']'];
    const children =
      n.kind === 'object'
        ? sortKeys
          ? [...n.entries].sort((a, b) => {
              const x = keyText(a[0]);
              const y = keyText(b[0]);
              return x < y ? -1 : x > y ? 1 : 0;
            })
          : n.entries
        : n.items;
    if (children.length === 0) {
      out.push(open, close);
      return;
    }
    const inner = pad + unit;
    out.push(open);
    children.forEach((child, i) => {
      if (i > 0) out.push(',');
      if (indent !== null) out.push('\n', inner);
      if (Array.isArray(child)) {
        out.push(child[0], indent === null ? ':' : ': ');
        write(child[1], inner);
      } else write(child, inner);
    });
    if (indent !== null) out.push('\n', pad);
    out.push(close);
  };
  write(node, '');
  return out.join('');
}

export type FormatResult = { ok: true; text: string } | { ok: false; error: JsonError };

/** Parses and prints in one go; an empty input gives an empty output. */
export function formatJson(text: string, options: FormatOptions): FormatResult {
  if (!text.trim()) return { ok: true, text: '' };
  const parsed = parseJson(text);
  return parsed.ok ? { ok: true, text: printJson(parsed.value, options) } : parsed;
}
