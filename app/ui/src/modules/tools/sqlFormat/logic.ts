// SQL formatting for the SQL Formatter tool, by sql-formatter. Its parse errors are read back into a line, a column
// and a reason the view can word: a character the dialect doesn't read, a quote never closed, a word that doesn't fit,
// a statement that stops too early. Pure functions, no DOM.
import { format } from 'sql-formatter';
import type { FormatResult, SqlError, SqlInput, SqlOptions } from './options';

export * from './options';



/** What closes each kind of quote a dialect may have: strings, quoted names, PostgreSQL's $$ … $$. */
const CLOSERS: Readonly<Record<string, string>> = { "'": "'", '"': '"', '`': '`', '[': ']', $$: '$$' };

const LEXER = /^Parse error: Unexpected "([\s\S]*?)" at line (\d+) column (\d+)/;
const PARSER = /^Parse error at token: ([\s\S]*?) at line (\d+) column (\d+)/;

/** Offset in `text` of a 1-based line and column. */
function offsetOf(text: string, line: number, column: number): number {
  let at = 0;
  for (let l = 1; l < line; l++) {
    const next = text.indexOf('\n', at);
    if (next < 0) break;
    at = next + 1;
  }
  return at + column - 1;
}

/** sql-formatter's error message, read back. */
export function readSqlError(text: string, message: string): SqlError {
  const lexed = LEXER.exec(message);
  if (lexed) {
    const [, rest, l, c] = lexed;
    const line = Number(l);
    const column = Number(c);
    const opener = rest.startsWith('$$') ? '$$' : rest[0] ?? '';
    const closer = CLOSERS[opener];
    // An opening quote with no closing one after it; a quote this dialect doesn't have, closed further on, is a stray character.
    if (closer && !text.includes(closer, offsetOf(text, line, column) + opener.length)) return { code: 'unclosedQuote', line, column, quote: opener };
    return { code: 'unexpectedChar', line, column, found: String.fromCodePoint(rest.codePointAt(0) ?? 0xfffd) };
  }
  const parsed = PARSER.exec(message);
  if (parsed) {
    const [, token, l, c] = parsed;
    const at = { line: Number(l), column: Number(c) };
    return token === '«EOF»' ? { code: 'unexpectedEnd', ...at } : { code: 'unexpectedToken', ...at, found: token };
  }
  if (/^Parse error: Invalid SQL/.test(message)) return { code: 'invalid' };
  return { code: 'failed', message: message.split('\n')[0] };
}

export const formatInput = ({ text, options }: SqlInput): FormatResult => formatSql(text, options);

/** Formats `text` in its dialect; an empty input gives an empty output. */
export function formatSql(text: string, { dialect, keywordCase, indent, blankLines }: SqlOptions): FormatResult {
  if (!text.trim()) return { ok: true, text: '' };
  try {
    const out = format(text, {
      language: dialect,
      keywordCase,
      dataTypeCase: keywordCase,
      functionCase: keywordCase,
      tabWidth: indent === '4' ? 4 : 2,
      useTabs: indent === 'tab',
      linesBetweenQueries: blankLines,
    });
    return { ok: true, text: out };
  } catch (e) {
    return { ok: false, error: readSqlError(text, e instanceof Error ? e.message : String(e)) };
  }
}
