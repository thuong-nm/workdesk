// JSON to a table and to CSV. The JSON is read by the JSON tool's parser (../jsonFormat/logic), which keeps numbers
// as written, so a 20-digit id reaches the CSV exactly. A row keeps the parsed values themselves (no copies); their
// text is made when a cell is shown or written.
import { printJson, type JsonNode } from '../jsonFormat/logic';

export interface Table {
  /** Column names, in the order they were first met. */
  columns: string[];
  /** One entry per row; `row[i]` is the value in column `i`, `undefined` when the row has none. */
  rows: (JsonNode | undefined)[][];
}

export type TableResult =
  | { ok: true; table: Table }
  /** The JSON is a lone string, number, true, false or null: there is nothing to lay out in rows. */
  | { ok: false; error: 'notTable' };

/** The column of an array of plain values (`["a", "b"]`). */
export const VALUE_COLUMN = 'value';

/** A string literal's text, or the literal as written when it isn't valid (it always is after parseJson). */
const decode = (raw: string): string => {
  try {
    return JSON.parse(raw) as string;
  } catch {
    return raw;
  }
};

/**
 * Lays out `root` as a table:
 * - an array of objects: one row per object, a column per key;
 * - a single object: one row;
 * - an array of arrays: one row per array, columns 1, 2, 3…;
 * - an array of plain values: one column, "value".
 * An array may mix these. With `flatten`, a nested object's keys become columns of their own (`address.city`);
 * otherwise, like an array in a cell, the object is shown as compact JSON.
 */
export function toTable(root: JsonNode, flatten: boolean): TableResult {
  if (root.kind === 'literal') return { ok: false, error: 'notTable' };
  const index = new Map<string, number>();
  const columns: string[] = [];
  const columnOf = (name: string) => {
    let i = index.get(name);
    if (i === undefined) {
      i = columns.length;
      index.set(name, i);
      columns.push(name);
    }
    return i;
  };

  const put = (row: (JsonNode | undefined)[], name: string, value: JsonNode) => {
    if (flatten && value.kind === 'object' && value.entries.length > 0) {
      for (const [key, inner] of value.entries) put(row, `${name}.${decode(key)}`, inner);
    } else row[columnOf(name)] = value;
  };

  const toRow = (item: JsonNode): (JsonNode | undefined)[] => {
    const row: (JsonNode | undefined)[] = [];
    if (item.kind === 'object') for (const [key, value] of item.entries) put(row, decode(key), value);
    else if (item.kind === 'array') item.items.forEach((value, i) => put(row, String(i + 1), value));
    else row[columnOf(VALUE_COLUMN)] = item;
    return row;
  };

  const rows = root.kind === 'object' ? [toRow(root)] : root.items.map(toRow);
  return { ok: true, table: { columns, rows } };
}

/** A cell's text: a string decoded, a number or true / false as written, null empty, an object or array as compact JSON. */
export function cellText(node: JsonNode | undefined): string {
  if (!node) return '';
  if (node.kind !== 'literal') return printJson(node, { indent: null, sortKeys: false });
  if (node.raw.startsWith('"')) return decode(node.raw);
  return node.raw === 'null' ? '' : node.raw;
}

/** What a cell holds, for how the table shows it. */
export type CellKind = 'empty' | 'string' | 'number' | 'boolean' | 'json';

export function cellKind(node: JsonNode | undefined): CellKind {
  if (!node || (node.kind === 'literal' && node.raw === 'null')) return 'empty';
  if (node.kind !== 'literal') return 'json';
  if (node.raw.startsWith('"')) return 'string';
  return node.raw === 'true' || node.raw === 'false' ? 'boolean' : 'number';
}

export type Delimiter = 'comma' | 'semicolon' | 'tab';
export const DELIMITERS: Record<Delimiter, string> = { comma: ',', semicolon: ';', tab: '\t' };

export interface CsvOptions {
  delimiter: Delimiter;
  /** The column names as the first line. */
  header: boolean;
  /** Between records: \r\n in a file (RFC 4180), \n on screen and for copying. */
  newline?: '\n' | '\r\n';
}

/** A field as RFC 4180 writes it: in double quotes (doubled inside) when it holds the delimiter, a quote or a line break. */
export function csvField(text: string, delimiter: string): string {
  return text.includes(delimiter) || text.includes('"') || text.includes('\n') || text.includes('\r') ? `"${text.replace(/"/g, '""')}"` : text;
}

export function toCsv({ columns, rows }: Table, { delimiter, header, newline = '\n' }: CsvOptions): string {
  if (columns.length === 0) return '';
  const sep = DELIMITERS[delimiter];
  const lines: string[] = [];
  if (header) lines.push(columns.map((c) => csvField(c, sep)).join(sep));
  for (const row of rows) {
    const fields: string[] = [];
    for (let i = 0; i < columns.length; i++) fields.push(csvField(cellText(row[i]), sep));
    // A lone empty field would be an empty line, which spreadsheets skip: it is written as "" instead.
    lines.push(fields.length === 1 && fields[0] === '' ? '""' : fields.join(sep));
  }
  return lines.join(newline);
}

/** The bytes Excel looks for at the start of a CSV to read it as UTF-8 rather than the computer's old code page. */
export const UTF8_BOM = Uint8Array.of(0xef, 0xbb, 0xbf);
