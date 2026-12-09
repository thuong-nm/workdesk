// Evaluates a parsed query (parse.ts) over parseJson's tree as RFC 9535 §2 says: nodelists in document order, each
// node with its location for its Normalized Path, and comparisons with the RFC's semantics (no type coercion,
// Nothing, deep equality, strings by code point). Numbers compare exactly as decimals, so 1 == 1.0 == 1e0, and
// 12345678901234567890 and 12345678901234567891 stay apart even though they are the same double.
import type { JsonNode } from '../jsonFormat/logic';
import { compileIRegexp } from './iregexp';
import type { Call, CompareOp, Logical, Operand, Query, Selector } from './parse';

/** Where a node is: its parent's location, and its index there or its member name as written in the JSON. */
export interface Location {
  up: Location | null;
  /** An array index, or a member's key as its raw JSON string (quotes and escapes included). */
  key: number | string;
}

/** A node of a nodelist; the root's location is null. */
export interface Found {
  node: JsonNode;
  loc: Location | null;
}

/** The query selects more nodes than the caller allows. */
export class TooMany extends Error {
  constructor(readonly limit: number) {
    super(`more than ${limit} nodes`);
  }
}

/** A JSON string literal's value (the JSON parser has checked it). */
export function decodeRaw(raw: string): string {
  return raw.indexOf('\\') < 0 ? raw.slice(1, -1) : (JSON.parse(raw) as string);
}

type ObjectNode = Extract<JsonNode, { kind: 'object' }>;

/** Above this many members an object gets a name → index map, built once; below it a scan is cheaper. */
const SCAN_MEMBERS = 16;
const memberMaps = new WeakMap<ObjectNode, Map<string, number>>();

/** Name → index of its last entry (a duplicate key, which isn't I-JSON, reads like JSON.parse: the last one wins). */
function members(obj: ObjectNode): Map<string, number> {
  let map = memberMaps.get(obj);
  if (!map) {
    map = new Map();
    obj.entries.forEach(([key], k) => map!.set(decodeRaw(key), k));
    memberMaps.set(obj, map);
  }
  return map;
}

function memberIndex(obj: ObjectNode, name: string): number {
  const { entries } = obj;
  if (entries.length > SCAN_MEMBERS) return members(obj).get(name) ?? -1;
  for (let k = entries.length - 1; k >= 0; k--) if (decodeRaw(entries[k][0]) === name) return k;
  return -1;
}

// --- Values ----------------------------------------------------------------------------------------------------

type Kind = 'object' | 'array' | 'string' | 'number' | 'true' | 'false' | 'null';

function kindOf(n: JsonNode): Kind {
  if (n.kind !== 'literal') return n.kind;
  const c = n.raw[0];
  return c === '"' ? 'string' : c === 't' ? 'true' : c === 'f' ? 'false' : c === 'n' ? 'null' : 'number';
}

/** A string node's value; undefined for anything else. */
function stringOf(n: JsonNode | undefined): string | undefined {
  return n?.kind === 'literal' && n.raw[0] === '"' ? decodeRaw(n.raw) : undefined;
}

/** A decimal number: sign × digits × 10^exp, digits without leading or trailing zeros (zero: sign 0). */
interface Decimal {
  sign: number;
  digits: string;
  exp: number;
}

const NUMBER = /^(-?)(\d+)(?:\.(\d+))?(?:[eE]([-+]?\d+))?$/;

function decimal(raw: string): Decimal {
  const m = NUMBER.exec(raw);
  if (!m) return { sign: 0, digits: '', exp: 0 };
  const all = m[2] + (m[3] ?? '');
  let exp = Number(m[4] ?? 0) - (m[3]?.length ?? 0);
  let start = 0;
  while (start < all.length && all[start] === '0') start++;
  let end = all.length;
  while (end > start && all[end - 1] === '0') {
    end--;
    exp++;
  }
  if (start === end) return { sign: 0, digits: '', exp: 0 };
  return { sign: m[1] ? -1 : 1, digits: all.slice(start, end), exp };
}

function compareDecimals(a: Decimal, b: Decimal): number {
  if (a.sign !== b.sign) return a.sign < b.sign ? -1 : 1;
  if (a.sign === 0) return 0;
  const ma = a.digits.length + a.exp;
  const mb = b.digits.length + b.exp;
  const magnitude = ma !== mb ? (ma < mb ? -1 : 1) : a.digits < b.digits ? -1 : a.digits > b.digits ? 1 : 0;
  return magnitude * a.sign;
}

/** Strings by Unicode code point (UTF-16 order differs for characters above U+FFFF against U+E000–U+FFFF). */
export function compareCodePoints(a: string, b: string): number {
  const n = Math.min(a.length, b.length);
  for (let i = 0; i < n; i++) {
    const x = a.charCodeAt(i);
    const y = b.charCodeAt(i);
    if (x === y) continue;
    const xs = x >= 0xd800 && x <= 0xdfff;
    const ys = y >= 0xd800 && y <= 0xdfff;
    if (xs && !ys && y >= 0xe000) return 1;
    if (ys && !xs && x >= 0xe000) return -1;
    return x - y;
  }
  return a.length - b.length;
}

/** The RFC's ==: Nothing equals only Nothing; same type and value, arrays and objects deeply. */
export function equal(a: JsonNode | undefined, b: JsonNode | undefined): boolean {
  if (a === undefined || b === undefined) return a === b;
  if (a === b) return true;
  const kind = kindOf(a);
  if (kind !== kindOf(b)) return false;
  if (a.kind === 'array' && b.kind === 'array') {
    return a.items.length === b.items.length && a.items.every((item, k) => equal(item, b.items[k]));
  }
  if (a.kind === 'object' && b.kind === 'object') {
    const ma = members(a);
    const mb = members(b);
    if (ma.size !== mb.size) return false;
    for (const [name, k] of ma) {
      const j = mb.get(name);
      if (j === undefined || !equal(a.entries[k][1], b.entries[j][1])) return false;
    }
    return true;
  }
  if (a.kind === 'literal' && b.kind === 'literal') {
    if (kind === 'number') return compareDecimals(decimal(a.raw), decimal(b.raw)) === 0;
    if (kind === 'string') return decodeRaw(a.raw) === decodeRaw(b.raw);
    return true; // true, false, null
  }
  return false;
}

/** The RFC's <: numbers and strings only; anything else (Nothing included) is never less. */
function less(a: JsonNode | undefined, b: JsonNode | undefined): boolean {
  if (a?.kind !== 'literal' || b?.kind !== 'literal') return false;
  const kind = kindOf(a);
  if (kind !== kindOf(b)) return false;
  if (kind === 'number') return compareDecimals(decimal(a.raw), decimal(b.raw)) < 0;
  if (kind === 'string') return compareCodePoints(decodeRaw(a.raw), decodeRaw(b.raw)) < 0;
  return false;
}

export function compare(op: CompareOp, a: JsonNode | undefined, b: JsonNode | undefined): boolean {
  switch (op) {
    case '==':
      return equal(a, b);
    case '!=':
      return !equal(a, b);
    case '<':
      return less(a, b);
    case '<=':
      return less(a, b) || equal(a, b);
    case '>':
      return less(b, a);
    case '>=':
      return less(b, a) || equal(a, b);
  }
}

function codePointLength(s: string): number {
  let n = 0;
  for (let i = 0; i < s.length; i++, n++) {
    const c = s.charCodeAt(i);
    if (c >= 0xd800 && c <= 0xdbff) {
      const d = s.charCodeAt(i + 1);
      if (d >= 0xdc00 && d <= 0xdfff) i++;
    }
  }
  return n;
}

const integer = (n: number): JsonNode => ({ kind: 'literal', raw: String(n) });

// --- Evaluation ------------------------------------------------------------------------------------------------

class Evaluator {
  /** An absolute query in a filter gives the same nodes for every candidate: evaluated once. */
  private absolute = new Map<Query, Found[]>();
  private readonly top: Found;

  constructor(
    root: JsonNode,
    private readonly limit: number,
  ) {
    this.top = { node: root, loc: null };
  }

  push(out: Found[], node: JsonNode, loc: Location | null) {
    if (out.length >= this.limit) throw new TooMany(this.limit);
    out.push({ node, loc });
  }

  query(q: Query, current: Found): Found[] {
    if (q.absolute) {
      const known = this.absolute.get(q);
      if (known) return known;
    }
    let list: Found[] = [q.absolute ? this.top : current];
    for (const seg of q.segments) {
      const next: Found[] = [];
      for (const f of list) {
        if (seg.descendant) this.descend(f, seg.selectors, next);
        else for (const sel of seg.selectors) this.select(sel, f, next);
      }
      list = next;
      if (list.length === 0) break;
    }
    if (q.absolute) this.absolute.set(q, list);
    return list;
  }

  /** The selectors applied to `from` and to each of its descendants, in document order (node before children). */
  descend(from: Found, selectors: Selector[], out: Found[]) {
    const stack: Found[] = [from];
    while (stack.length) {
      const f = stack.pop()!;
      for (const sel of selectors) this.select(sel, f, out);
      const n = f.node;
      if (n.kind === 'array') {
        for (let k = n.items.length - 1; k >= 0; k--) stack.push({ node: n.items[k], loc: { up: f.loc, key: k } });
      } else if (n.kind === 'object') {
        for (let k = n.entries.length - 1; k >= 0; k--) stack.push({ node: n.entries[k][1], loc: { up: f.loc, key: n.entries[k][0] } });
      }
    }
  }

  select(sel: Selector, f: Found, out: Found[]) {
    const n = f.node;
    switch (sel.kind) {
      case 'name': {
        if (n.kind !== 'object') return;
        const k = memberIndex(n, sel.name);
        if (k >= 0) this.push(out, n.entries[k][1], { up: f.loc, key: n.entries[k][0] });
        return;
      }
      case 'wildcard':
        if (n.kind === 'array') n.items.forEach((item, k) => this.push(out, item, { up: f.loc, key: k }));
        else if (n.kind === 'object') for (const [key, value] of n.entries) this.push(out, value, { up: f.loc, key });
        return;
      case 'index': {
        if (n.kind !== 'array') return;
        const k = sel.index < 0 ? n.items.length + sel.index : sel.index;
        if (k >= 0 && k < n.items.length) this.push(out, n.items[k], { up: f.loc, key: k });
        return;
      }
      case 'slice': {
        if (n.kind !== 'array') return;
        for (const k of sliceIndexes(n.items.length, sel.start, sel.end, sel.step)) this.push(out, n.items[k], { up: f.loc, key: k });
        return;
      }
      case 'filter':
        if (n.kind === 'array') {
          n.items.forEach((item, k) => {
            const child: Found = { node: item, loc: { up: f.loc, key: k } };
            if (this.test(sel.expr, child)) this.push(out, child.node, child.loc);
          });
        } else if (n.kind === 'object') {
          for (const [key, value] of n.entries) {
            const child: Found = { node: value, loc: { up: f.loc, key } };
            if (this.test(sel.expr, child)) this.push(out, child.node, child.loc);
          }
        }
        return;
    }
  }

  test(e: Logical, current: Found): boolean {
    switch (e.kind) {
      case 'or':
        return e.items.some((item) => this.test(item, current));
      case 'and':
        return e.items.every((item) => this.test(item, current));
      case 'not':
        return !this.test(e.expr, current);
      case 'exists':
        return this.query(e.query, current).length > 0;
      case 'test':
        return this.logicalCall(e.call, current);
      case 'compare':
        return compare(e.op, this.value(e.left, current), this.value(e.right, current));
    }
  }

  /** A ValueType operand: a literal, the one node of a singular query, or a function's value; undefined is Nothing. */
  value(o: Operand, current: Found): JsonNode | undefined {
    switch (o.kind) {
      case 'literal':
        return o.value;
      case 'query': {
        const found = this.query(o.query, current);
        return found.length === 1 ? found[0].node : undefined;
      }
      case 'call':
        return this.valueCall(o.call, current);
      case 'logical':
        return undefined; // not well-typed: the parser refuses it
    }
  }

  nodes(o: Operand, current: Found): Found[] {
    return o.kind === 'query' ? this.query(o.query, current) : [];
  }

  valueCall(call: Call, current: Found): JsonNode | undefined {
    const [arg] = call.args;
    switch (call.name) {
      case 'length': {
        const v = this.value(arg, current);
        if (!v) return undefined;
        if (v.kind === 'array') return integer(v.items.length);
        if (v.kind === 'object') return integer(v.entries.length > SCAN_MEMBERS ? members(v).size : new Set(v.entries.map(([k]) => decodeRaw(k))).size);
        const s = stringOf(v);
        return s === undefined ? undefined : integer(codePointLength(s));
      }
      case 'count':
        return integer(this.nodes(arg, current).length);
      case 'value': {
        const found = this.nodes(arg, current);
        return found.length === 1 ? found[0].node : undefined;
      }
      default:
        return undefined;
    }
  }

  logicalCall(call: Call, current: Found): boolean {
    if (call.name !== 'match' && call.name !== 'search') return false;
    const text = stringOf(this.value(call.args[0], current));
    const pattern = stringOf(this.value(call.args[1], current));
    if (text === undefined || pattern === undefined) return false;
    const re = compileIRegexp(pattern, call.name === 'match');
    return re ? re.test(text) : false;
  }
}

/** The indexes a slice selects in an array of `len` items, in order (RFC 9535 §2.3.4.2.2). */
export function* sliceIndexes(len: number, start: number | null, end: number | null, step: number | null): Generator<number> {
  const st = step ?? 1;
  if (st === 0) return;
  const norm = (i: number) => (i >= 0 ? i : len + i);
  if (st > 0) {
    const lower = Math.min(Math.max(norm(start ?? 0), 0), len);
    const upper = Math.min(Math.max(norm(end ?? len), 0), len);
    for (let i = lower; i < upper; i += st) yield i;
  } else {
    const upper = Math.min(Math.max(norm(start ?? len - 1), -1), len - 1);
    const lower = Math.min(Math.max(norm(end ?? -len - 1), -1), len - 1);
    for (let i = upper; lower < i; i += st) yield i;
  }
}

/** The nodes `query` selects in `root`, in order; throws TooMany past `limit` nodes in one nodelist. */
export function evaluateQuery(query: Query, root: JsonNode, limit = Infinity): Found[] {
  const e = new Evaluator(root, limit);
  return e.query(query, { node: root, loc: null });
}

const NAME_ESCAPES: Record<string, string> = { '\b': '\\b', '\f': '\\f', '\n': '\\n', '\r': '\\r', '\t': '\\t', "'": "\\'", '\\': '\\\\' };

/** A member name as a Normalized Path writes it between single quotes (RFC 9535 §2.7). */
export function escapeName(name: string): string {
  let out = '';
  for (const c of name) {
    const escaped = NAME_ESCAPES[c];
    if (escaped) out += escaped;
    else if (c.charCodeAt(0) < 0x20) out += `\\u00${c.charCodeAt(0).toString(16).padStart(2, '0')}`;
    else out += c;
  }
  return out;
}

/** The Normalized Path of a location: `$['store']['book'][0]`. */
export function normalizedPath(loc: Location | null): string {
  const parts: string[] = [];
  for (let l = loc; l; l = l.up) parts.push(typeof l.key === 'number' ? `[${l.key}]` : `['${escapeName(decodeRaw(l.key))}']`);
  parts.push('$');
  return parts.reverse().join('');
}
