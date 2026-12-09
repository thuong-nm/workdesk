// A JSONPath Tester run: the JSON parsed (big numbers and key order kept), the query parsed and evaluated, and the
// matches printed as the view shows them. It runs in a worker (jsonPath.worker.ts, runner.ts), so everything it
// returns is plain data, already cut to what the view can show.
import { parseJson, type JsonError, type JsonNode, type ParseResult as JsonParse } from '../jsonFormat/logic';
import { evaluateQuery, normalizedPath, TooMany } from './evaluate';
import { parseQuery, type QueryError } from './parse';

/** A nodelist longer than this stops the run (`$..*..*` on a big document): the answer would not fit anyway. */
export const MAX_NODES = 1_000_000;
/** The list shows this many matches; the output pane has them all (up to OUTPUT_CHARS). */
export const MAX_ROWS = 200;
/** A value in the list is cut after this many characters. */
export const ROW_CHARS = 2000;
/** The output pane holds the values (or paths) that fit in this many characters. */
export const OUTPUT_CHARS = 2_000_000;

export type OutputKind = 'values' | 'paths';

export interface RunInput {
  json: string;
  /** Empty: only check the JSON. */
  query: string;
  pretty: boolean;
  output: OutputKind;
}

export interface Row {
  path: string;
  value: string;
  /** The value was cut at ROW_CHARS. */
  cut: boolean;
}

export type RunResult =
  /** The JSON is valid; there was no query to run. */
  | { kind: 'valid' }
  | { kind: 'json'; error: JsonError }
  | { kind: 'query'; error: QueryError }
  | { kind: 'tooMany'; limit: number }
  | { kind: 'failed'; message: string }
  | {
      kind: 'done';
      count: number;
      /** The first MAX_ROWS matches. */
      rows: Row[];
      /** A JSON array of the values or of the paths. */
      output: string;
      /** How many of the `count` items the output holds (fewer when it would pass OUTPUT_CHARS). */
      shown: number;
    };

class Full extends Error {}

/**
 * `node` as JSON, pretty (2 spaces; lines after the first start with `pad`) or compact (no spaces), with its literals as
 * written. Stops past `limit` characters: then the text is cut there and `cut` is true.
 */
export function printNode(node: JsonNode, pretty: boolean, limit = Infinity, pad = ''): { text: string; cut: boolean } {
  const out: string[] = [];
  let size = 0;
  const put = (s: string) => {
    out.push(s);
    size += s.length;
    if (size > limit) throw new Full();
  };
  const write = (n: JsonNode, indent: string) => {
    if (n.kind === 'literal') return put(n.raw);
    const [open, close] = n.kind === 'object' ? ['{', '}'] : ['[', ']'];
    const count = n.kind === 'object' ? n.entries.length : n.items.length;
    if (count === 0) return put(open + close);
    const inner = indent + '  ';
    put(open);
    for (let k = 0; k < count; k++) {
      if (k > 0) put(',');
      if (pretty) put(`\n${inner}`);
      if (n.kind === 'object') {
        put(n.entries[k][0]);
        put(pretty ? ': ' : ':');
        write(n.entries[k][1], inner);
      } else write(n.items[k], inner);
    }
    put(pretty ? `\n${indent}${close}` : close);
  };
  try {
    write(node, pad);
    return { text: out.join(''), cut: false };
  } catch (e) {
    if (!(e instanceof Full)) throw e;
    const text = out.join('');
    // Never half a surrogate pair.
    const end = /[\uD800-\uDBFF]/.test(text[limit - 1] ?? '') ? limit - 1 : limit;
    return { text: text.slice(0, end), cut: true };
  }
}

/** The last document parsed: running another query on the same JSON doesn't parse it again. */
let lastJson: { text: string; parsed: JsonParse } | null = null;

function parseCached(text: string): JsonParse {
  if (lastJson?.text !== text) lastJson = { text, parsed: parseJson(text) };
  return lastJson.parsed;
}

/** Parses the JSON and runs the query on it. */
export function runJsonPath(input: RunInput): RunResult {
  try {
    const doc = parseCached(input.json);
    if (!doc.ok) return { kind: 'json', error: doc.error };
    if (!input.query) return { kind: 'valid' };
    const query = parseQuery(input.query);
    if (!query.ok) return { kind: 'query', error: query.error };
    const found = evaluateQuery(query.query, doc.value, MAX_NODES);
    const rows: Row[] = found.slice(0, MAX_ROWS).map((f) => {
      const { text, cut } = printNode(f.node, input.pretty, ROW_CHARS);
      return { path: normalizedPath(f.loc), value: text, cut };
    });

    // The output: a JSON array of whole items, as many as fit.
    const parts: string[] = ['['];
    let size = 1;
    let shown = 0;
    const pad = input.pretty ? '  ' : '';
    for (let k = 0; k < found.length; k++) {
      const room = OUTPUT_CHARS - size;
      const item =
        input.output === 'paths'
          ? { text: JSON.stringify(normalizedPath(found[k].loc)), cut: false }
          : printNode(found[k].node, input.pretty, room, pad);
      if (item.cut || item.text.length > room) break;
      const lead = `${k > 0 ? ',' : ''}${input.pretty ? '\n  ' : ''}`;
      parts.push(lead, item.text);
      size += lead.length + item.text.length;
      shown++;
    }
    parts.push(input.pretty && shown > 0 ? '\n]' : ']');
    return { kind: 'done', count: found.length, rows, output: parts.join(''), shown };
  } catch (e) {
    if (e instanceof TooMany) return { kind: 'tooMany', limit: e.limit };
    return { kind: 'failed', message: e instanceof Error ? e.message : String(e) };
  }
}
