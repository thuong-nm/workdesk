// JSON ⇄ YAML that keeps numbers exactly as written: 12345678901234567890 and 1.50 come out as they went in, both ways,
// and the keys keep their order. JSON is read by the JSON tool's parser (it keeps every literal as written); YAML by
// `yaml`, with its number tags wrapped so that each number keeps its source text. Pure functions, no DOM.
import { Document, isScalar, parseAllDocuments, visit, type DocumentOptions, type ParseOptions, type SchemaOptions, type Tags } from 'yaml';
import { bytesToBase64 } from '../lib/bytes';
import { position } from '../lib/text';
import { parseJson, printJson, type JsonError, type JsonNode } from '../jsonFormat/logic';

export type Direction = 'jsonToYaml' | 'yamlToJson';
export type Indent = '2' | '4';

/** A number as its document wrote it; `value` is what `yaml` made of it (a number, a bigint, or a Scalar holding one). */
class RawNumber {
  constructor(
    readonly source: string,
    readonly value?: unknown,
  ) {}
}

/** Why the YAML can't be read; the view words it (S.tool.jsonYaml.yamlErrors). */
export type YamlErrorCode =
  | 'badIndent'
  | 'tabIndent'
  | 'duplicateKey'
  | 'unclosedQuote'
  | 'missingValue'
  | 'unclosedFlow'
  | 'blockInFlow'
  | 'badEscape'
  | 'reservedStart'
  | 'multilineKey'
  | 'unexpected'
  | 'unknownAlias'
  | 'aliasLimit'
  | 'recursive'
  | 'tooDeep'
  | 'other';

export interface YamlError {
  code: YamlErrorCode;
  /** 1-based, when known. */
  line?: number;
  column?: number;
  /** The key, the alias name or the character at fault; for `other`, the library's message. */
  detail?: string;
}

export type ConvertResult =
  | {
      ok: true;
      text: string;
      /** YAML → JSON: how many documents the stream held (more than one: the JSON is an array of them). */
      documents?: number;
      /** YAML → JSON: a .inf or .nan became null. */
      nonFinite?: boolean;
    }
  | { ok: false; json: JsonError }
  | { ok: false; yaml: YamlError };

// ---------------------------------------------------------------------------------------------------------------
// JSON → YAML

/** Writes a RawNumber as its text: a JSON number is a YAML 1.2 number as it stands. */
const rawNumberTag = {
  identify: (value: unknown) => value instanceof RawNumber,
  default: true,
  tag: 'tag:yaml.org,2002:float',
  resolve: (source: string) => source,
  stringify: ({ value }: { value: unknown }) => (value as RawNumber).source,
};

/** The JSON tree as values `yaml` can write: objects as Maps (keys in order), numbers as their text. */
function fromJson(node: JsonNode): unknown {
  if (node.kind === 'object') return new Map(node.entries.map(([key, value]) => [JSON.parse(key) as string, fromJson(value)]));
  if (node.kind === 'array') return node.items.map(fromJson);
  const raw = node.raw;
  if (raw === 'true') return true;
  if (raw === 'false') return false;
  if (raw === 'null') return null;
  if (raw.startsWith('"')) return JSON.parse(raw) as string;
  return new RawNumber(raw);
}

export function jsonToYaml(text: string, indent: Indent): ConvertResult {
  if (!text.trim()) return { ok: true, text: '' };
  const parsed = parseJson(text);
  if (!parsed.ok) return { ok: false, json: parsed.error };
  // compat 1.1: strings such as "yes", "on" or "0755", which a YAML 1.1 reader takes for a boolean or a number, are quoted.
  const options: DocumentOptions & SchemaOptions = { customTags: [rawNumberTag], compat: 'yaml-1.1' };
  const doc = new Document(fromJson(parsed.value), options);
  return { ok: true, text: doc.toString({ indent: Number(indent), lineWidth: 0 }) };
}

// ---------------------------------------------------------------------------------------------------------------
// YAML → JSON

const NUMBER_TAGS = new Set(['tag:yaml.org,2002:int', 'tag:yaml.org,2002:float']);

/** The schema's tags, with each number tag keeping the source text of what it reads. */
const keepNumberSource = (tags: Tags): Tags =>
  tags.map((tag) => {
    if (typeof tag !== 'object' || !NUMBER_TAGS.has(tag.tag) || 'nodeClass' in tag) return tag;
    const resolve = tag.resolve as (source: string, ...rest: unknown[]) => unknown;
    return { ...tag, resolve: (source: string, ...rest: unknown[]) => new RawNumber(source, resolve(source, ...rest)) };
  }) as Tags;

const DECIMAL = /^([-+]?)(\d*)(?:\.(\d*))?(?:[eE]([-+]?\d+))?$/;
const RADIX = /^([-+]?)0([xob])([0-9a-f]+)$/i;

/** A YAML number as JSON writes it, as exactly as its source allows; `null` for .inf and .nan (JSON has neither). */
export function jsonNumber(source: string, value: unknown): string | null {
  const v = isScalar(value) ? value.value : value;
  if (typeof v === 'number' && !Number.isFinite(v)) return null;
  const text = source.replace(/_/g, '');
  const m = DECIMAL.exec(text);
  if (m && (m[2] || m[3])) {
    const [, sign, whole, fraction, exponent] = m;
    // +1 → 1, 007 → 7, .5 → 0.5, 1. → 1.0: JSON's forms of the same number.
    const json = `${sign === '-' ? '-' : ''}${whole.replace(/^0+(?=\d)/, '') || '0'}${fraction === undefined ? '' : `.${fraction || '0'}`}${exponent === undefined ? '' : `e${exponent}`}`;
    // YAML 1.1 reads 0755 as octal: when the library read another number, its reading wins.
    if (typeof v !== 'number' && typeof v !== 'bigint') return json;
    if (Number(json) === Number(v)) return json;
  }
  const r = RADIX.exec(text);
  if (r) {
    const n = BigInt(`0${r[2].toLowerCase()}${r[3]}`);
    return (r[1] === '-' ? -n : n).toString();
  }
  if (typeof v === 'bigint') return v.toString();
  if (typeof v === 'number') return String(v);
  return null;
}

/** A number as a JSON key: its JSON text, or its source for .inf and .nan. */
const numberKey = (n: RawNumber) => jsonNumber(n.source, n.value) ?? n.source;

class YamlFail {
  constructor(readonly error: YamlError) {}
}

const quote = (s: string) => JSON.stringify(s);

/** A YAML value (from `toJS` with maps as Maps) as a JSON tree. */
function toJsonNode(value: unknown, path: Set<unknown>, flags: { nonFinite: boolean }): JsonNode {
  if (value === null || value === undefined) return { kind: 'literal', raw: 'null' };
  if (typeof value === 'boolean') return { kind: 'literal', raw: String(value) };
  if (typeof value === 'string') return { kind: 'literal', raw: quote(value) };
  if (typeof value === 'bigint') return { kind: 'literal', raw: value.toString() };
  if (typeof value === 'number') {
    if (Number.isFinite(value)) return { kind: 'literal', raw: String(value) };
    flags.nonFinite = true;
    return { kind: 'literal', raw: 'null' };
  }
  if (value instanceof RawNumber) {
    const raw = jsonNumber(value.source, value.value);
    if (raw === null) flags.nonFinite = true;
    return { kind: 'literal', raw: raw ?? 'null' };
  }
  if (value instanceof Date) return { kind: 'literal', raw: quote(value.toISOString()) };
  if (value instanceof Uint8Array) return { kind: 'literal', raw: quote(bytesToBase64(value)) };
  if (typeof value !== 'object') return { kind: 'literal', raw: quote(String(value)) };
  // An alias inside its own anchor makes a loop, which JSON can't hold.
  if (path.has(value)) throw new YamlFail({ code: 'recursive' });
  path.add(value);
  try {
    if (value instanceof Map) {
      // Keys that read the same once written as JSON strings (1 and "1") are one key: the last value wins.
      const entries = new Map<string, JsonNode>();
      for (const [k, v] of value) entries.set(quote(keyText(k, path, flags)), toJsonNode(v, path, flags));
      return { kind: 'object', entries: [...entries] };
    }
    if (Array.isArray(value) || value instanceof Set) return { kind: 'array', items: [...value].map((v) => toJsonNode(v, path, flags)) };
    return { kind: 'literal', raw: quote(String(value)) };
  } finally {
    path.delete(value);
  }
}

/** A mapping key as a JSON key: numbers as JSON writes them, null and booleans as their words, a collection as JSON. */
function keyText(key: unknown, path: Set<unknown>, flags: { nonFinite: boolean }): string {
  if (typeof key === 'string') return key;
  if (key instanceof RawNumber) return numberKey(key);
  const node = toJsonNode(key, path, flags);
  // A date or binary key is its text; null, a boolean or a collection, its JSON on one line.
  return node.kind === 'literal' && node.raw.startsWith('"') ? (JSON.parse(node.raw) as string) : printJson(node, { indent: null, sortKeys: false });
}

/** Two keys are the same when their values are, two numbers when they write the same (the wrapper makes each new). */
const sameKey = (a: unknown, b: unknown): boolean => {
  if (a === b) return true;
  if (!isScalar(a) || !isScalar(b)) return false;
  const [x, y] = [a.value, b.value];
  if (x instanceof RawNumber || y instanceof RawNumber) return x instanceof RawNumber && y instanceof RawNumber && numberKey(x) === numberKey(y);
  return x === y;
};

const CODES: Partial<Record<string, YamlErrorCode>> = {
  BAD_INDENT: 'badIndent',
  TAB_AS_INDENT: 'tabIndent',
  DUPLICATE_KEY: 'duplicateKey',
  BLOCK_IN_FLOW: 'blockInFlow',
  BAD_DQ_ESCAPE: 'badEscape',
  BAD_SCALAR_START: 'reservedStart',
  MULTILINE_IMPLICIT_KEY: 'multilineKey',
  UNEXPECTED_TOKEN: 'unexpected',
};

/** The library's first error, as one of ours where it is one we can word. */
function readError(text: string, error: { code: string; message: string; pos: [number, number]; linePos?: { line: number; col: number }[] }): YamlError {
  const at = error.linePos?.[0];
  const where = at ? { line: at.line, column: at.col } : {};
  const found = text.slice(error.pos[0], Math.max(error.pos[1], error.pos[0] + 1)).split('\n')[0].slice(0, 40);
  let code = CODES[error.code];
  if (error.code === 'MISSING_CHAR') {
    code = /quote/i.test(error.message) ? 'unclosedQuote' : /map values/i.test(error.message) ? 'missingValue' : undefined;
  }
  if (code === 'badIndent' && /flow (sequence|map)/i.test(error.message)) code = 'unclosedFlow';
  if (code === 'unclosedQuote') return { code, ...where, detail: /'quote/.test(error.message) ? "'" : '"' };
  if (code === 'unclosedFlow') return { code, ...where, detail: /flow map/i.test(error.message) ? '}' : ']' };
  if (code) return { code, ...where, detail: found };
  // The message without its " at line …, column …:" and the excerpt after it, which the view says its own way.
  return { code: 'other', ...where, detail: error.message.split('\n')[0].replace(/ at line \d+, column \d+:?$/, '') };
}

/** Where the first alias with no anchor before it is. */
function unknownAlias(text: string, doc: Document.Parsed): YamlError | null {
  let found: YamlError | null = null;
  visit(doc, {
    Alias(_, node) {
      if (node.resolve(doc)) return undefined;
      found = { code: 'unknownAlias', ...position(text, node.range?.[0] ?? 0), detail: node.source };
      return visit.BREAK;
    },
  });
  return found;
}

/** One document's value as a JSON tree. */
function documentJson(text: string, doc: Document.Parsed, flags: { nonFinite: boolean }): JsonNode {
  const first = doc.errors[0];
  if (first) throw new YamlFail(readError(text, first));
  let value: unknown;
  try {
    // Maps keep their keys' order (an object would put "2" before "b"); the alias limit is the library's guard against
    // a "billion laughs".
    value = doc.toJS({ mapAsMap: true });
  } catch (e) {
    if (e instanceof ReferenceError && /unresolved alias/i.test(e.message)) throw new YamlFail(unknownAlias(text, doc) ?? { code: 'unknownAlias' });
    if (e instanceof ReferenceError && /alias count/i.test(e.message)) throw new YamlFail({ code: 'aliasLimit' });
    throw e;
  }
  return toJsonNode(value, new Set(), flags);
}

export function yamlToJson(text: string, indent: Indent): ConvertResult {
  if (!text.trim()) return { ok: true, text: '' };
  // Merge keys (<<: *defaults) as YAML 1.1 has them: Compose and CI files lean on them.
  const options: ParseOptions & DocumentOptions & SchemaOptions = { merge: true, customTags: keepNumberSource, uniqueKeys: sameKey };
  const flags = { nonFinite: false };
  let values: JsonNode[];
  try {
    values = parseAllDocuments(text, options).map((doc) => documentJson(text, doc, flags));
  } catch (e) {
    if (e instanceof YamlFail) return { ok: false, yaml: e.error };
    if (e instanceof RangeError) return { ok: false, yaml: { code: 'tooDeep' } };
    throw e;
  }
  // Only comments: no document.
  if (values.length === 0) return { ok: true, text: '' };
  // Several documents (--- between them): one JSON array, a document an item.
  const root: JsonNode = values.length === 1 ? values[0] : { kind: 'array', items: values };
  return { ok: true, text: printJson(root, { indent, sortKeys: false }), documents: values.length, nonFinite: flags.nonFinite };
}

export function convert(text: string, direction: Direction, indent: Indent): ConvertResult {
  return direction === 'jsonToYaml' ? jsonToYaml(text, indent) : yamlToJson(text, indent);
}
