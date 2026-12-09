// JSONPath queries (RFC 9535) parsed into the tree evaluate.ts walks. The parser follows the RFC's grammar to the
// letter, with its well-typedness rules for function extensions (§2.4.3). A query it refuses gets an error code, the
// offset at fault and what the message needs; strings.ts words it and says how to fix it.
import type { JsonNode } from '../jsonFormat/logic';
import { translateIRegexp, type RegexHint } from './iregexp';

export type FnName = 'length' | 'count' | 'match' | 'search' | 'value';
/** The RFC's types of function parameters and results: ValueType, LogicalType and NodesType. */
export type FnType = 'value' | 'logical' | 'nodes';

export const FUNCTIONS: Record<FnName, { params: readonly FnType[]; result: FnType }> = {
  length: { params: ['value'], result: 'value' },
  count: { params: ['nodes'], result: 'value' },
  match: { params: ['value', 'value'], result: 'logical' },
  search: { params: ['value', 'value'], result: 'logical' },
  value: { params: ['nodes'], result: 'value' },
};

const isFunction = (name: string): name is FnName => Object.prototype.hasOwnProperty.call(FUNCTIONS, name);

export interface Query {
  /** Starts at `$` (the document) rather than `@` (the current node in a filter). */
  absolute: boolean;
  segments: Segment[];
  /** Child segments of one name or index each: at most one node (RFC "singular query"). */
  singular: boolean;
  /** Offsets of the query's text in the whole query. */
  start: number;
  end: number;
}

export interface Segment {
  /** `..`: the selectors apply to the node and to all its descendants. */
  descendant: boolean;
  selectors: Selector[];
}

export type Selector =
  | { kind: 'name'; name: string }
  | { kind: 'wildcard' }
  | { kind: 'index'; index: number }
  | { kind: 'slice'; start: number | null; end: number | null; step: number | null }
  | { kind: 'filter'; expr: Logical };

export type CompareOp = '==' | '!=' | '<' | '<=' | '>' | '>=';

export type Logical =
  | { kind: 'or'; items: Logical[] }
  | { kind: 'and'; items: Logical[] }
  | { kind: 'not'; expr: Logical }
  | { kind: 'compare'; op: CompareOp; left: Operand; right: Operand }
  /** A query as a test: true when it selects at least one node. */
  | { kind: 'exists'; query: Query }
  /** A function as a test: its LogicalType result, or a NodesType result that isn't empty. */
  | { kind: 'test'; call: Call };

/** What a comparison or a function argument is made of. */
export type Operand =
  | { kind: 'literal'; value: JsonNode }
  | { kind: 'query'; query: Query }
  | { kind: 'call'; call: Call }
  | { kind: 'logical'; expr: Logical };

export interface Call {
  name: FnName;
  args: Operand[];
}

export type QueryErrorCode =
  | 'empty'
  | 'leadingSpace'
  | 'trailingSpace'
  | 'noRoot'
  | 'currentOutsideFilter'
  | 'expectedSegment'
  | 'missingDot'
  | 'spaceAfterDot'
  | 'badShorthand'
  | 'digitName'
  | 'quoteName'
  | 'dotBeforeBracket'
  | 'expectedAfterDescendant'
  | 'emptyBrackets'
  | 'unclosedBracket'
  | 'trailingComma'
  | 'expectedSelector'
  | 'unquotedName'
  | 'missingQuestion'
  | 'scriptExpression'
  | 'unclosedString'
  | 'badEscape'
  | 'loneSurrogate'
  | 'controlChar'
  | 'badInt'
  | 'intRange'
  | 'badNumber'
  | 'expectedOperand'
  | 'unclosedParen'
  | 'singleEquals'
  | 'tripleEquals'
  | 'singleAnd'
  | 'singlePipe'
  | 'logicWord'
  | 'regexOperator'
  | 'literalCase'
  | 'bareWord'
  | 'spaceBeforeParen'
  | 'unknownFunction'
  | 'arity'
  | 'argNotSingular'
  | 'argNotValue'
  | 'argNotNodes'
  | 'argNotLogical'
  | 'compareNotSingular'
  | 'compareLogical'
  | 'compareTest'
  | 'notComparison'
  | 'testValue'
  | 'literalTest'
  | 'chainedComparison'
  | 'tooDeep';

export interface QueryError {
  code: QueryErrorCode;
  /** Offset (0-based, in UTF-16 units) of the character at fault. */
  at: number;
  /** The character found there; none at the end of the query. */
  found?: string;
  /** A piece of the query the message quotes (a name, a number, a sub-query). */
  text?: string;
  /** The query written the right way, when there is one. */
  fix?: string;
  /** The function in question. */
  fn?: string;
  /** Offset of the bracket, parenthesis or quote left open. */
  open?: number;
  /** How many arguments the function takes. */
  count?: number;
}

/** Valid, but likely not what was meant: a match() or search() pattern that isn't I-Regexp, so matches nothing. */
export interface QueryWarning {
  code: 'badRegex';
  /** Offset of the pattern's literal in the query. */
  at: number;
  fn: string;
  /** Offset in the pattern where it stops being I-Regexp. */
  offset: number;
  hint?: RegexHint;
}

export type ParseResult = { ok: true; query: Query; warnings: QueryWarning[] } | { ok: false; error: QueryError };

/** The largest index or slice bound: I-JSON's exact integers, ±(2^53 − 1). */
export const MAX_INT = 9007199254740991;
/** Brackets, parentheses and function calls nested deeper than this are refused rather than risk the call stack. */
const MAX_NESTING = 100;

class Fail extends Error {
  constructor(readonly error: QueryError) {
    super(error.code);
  }
}

const isBlank = (c: string | undefined) => c === ' ' || c === '\t' || c === '\n' || c === '\r';
const isDigit = (c: string | undefined) => c !== undefined && c >= '0' && c <= '9';
const isAlpha = (c: number) => (c >= 0x41 && c <= 0x5a) || (c >= 0x61 && c <= 0x7a);
/** name-first: ALPHA, _, or any code point from U+0080 except surrogates. */
const isNameFirst = (c: number | undefined) =>
  c !== undefined && (isAlpha(c) || c === 0x5f || (c >= 0x80 && c <= 0xd7ff) || (c >= 0xe000 && c <= 0x10ffff));
const isNameChar = (c: number | undefined) => isNameFirst(c) || (c !== undefined && c >= 0x30 && c <= 0x39);

const WORD = /[A-Za-z_][A-Za-z0-9_]*/y;
const NUMBER = /-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][-+]?[0-9]+)?/y;
const NUMBER_RUN = /[-+.0-9A-Za-z_]*/y;
const INT_RUN = /[-+]?[0-9]*(?:\.[0-9]*)?(?:[eE][-+]?[0-9]*)?/y;
const LITERALS = ['true', 'false', 'null'];

function sticky(re: RegExp, text: string, at: number): string {
  re.lastIndex = at;
  return re.exec(text)?.[0] ?? '';
}

/** A query operand while parsing, with where it starts. */
interface Parsed {
  operand: Operand;
  start: number;
  /** Its result type, for a function call. */
  type?: FnType;
}

class Parser {
  i = 0;
  depth = 0;
  warnings: QueryWarning[] = [];

  constructor(readonly s: string) {}

  found(at = this.i): string | undefined {
    return at < this.s.length ? String.fromCodePoint(this.s.codePointAt(at)!) : undefined;
  }

  fail(code: QueryErrorCode, at = this.i, extra: Partial<QueryError> = {}): never {
    throw new Fail({ code, at, found: this.found(at), ...extra });
  }

  skip() {
    while (isBlank(this.s[this.i])) this.i++;
  }

  enter() {
    if (++this.depth > MAX_NESTING) this.fail('tooDeep');
  }

  leave() {
    this.depth--;
  }

  /** `$` or `@` at `i`, then its segments. */
  query(): Query {
    const start = this.i;
    const absolute = this.s[this.i] === '$';
    this.i++;
    // `$store`, `@price`: the dot is missing.
    if (isNameFirst(this.s.codePointAt(this.i))) {
      const name = sticky(/[^\s.[\]()=!<>&|,'"]+/y, this.s, this.i);
      this.fail('missingDot', this.i, { fix: `${this.s[start]}.${name}` });
    }
    const segments = this.segments();
    const singular = segments.every(
      (seg) => !seg.descendant && seg.selectors.length === 1 && (seg.selectors[0].kind === 'name' || seg.selectors[0].kind === 'index'),
    );
    return { absolute, segments, singular, start, end: this.i };
  }

  segments(): Segment[] {
    const out: Segment[] = [];
    for (;;) {
      const save = this.i;
      this.skip();
      const c = this.s[this.i];
      if (c === '.' && this.s[this.i + 1] === '.') {
        this.i += 2;
        out.push(this.afterDots());
      } else if (c === '.') {
        this.i++;
        out.push({ descendant: false, selectors: [this.afterDot()] });
      } else if (c === '[') {
        out.push({ descendant: false, selectors: this.bracket() });
      } else {
        this.i = save;
        return out;
      }
    }
  }

  /** What follows a single dot: `*` or a member name. */
  afterDot(): Selector {
    const s = this.s;
    const c = s[this.i];
    if (c === '*') {
      this.i++;
      return { kind: 'wildcard' };
    }
    if (isNameFirst(s.codePointAt(this.i))) return this.shorthand();
    if (isBlank(c)) this.fail('spaceAfterDot');
    if (isDigit(c)) this.digitName('');
    if (c === '[') this.fail('dotBeforeBracket', this.i - 1);
    return this.fail('badShorthand');
  }

  /** What follows `..`: `*`, a member name or a bracketed selection. */
  afterDots(): Segment {
    const s = this.s;
    const c = s[this.i];
    if (c === '[') return { descendant: true, selectors: this.bracket() };
    if (c === '*') {
      this.i++;
      return { descendant: true, selectors: [{ kind: 'wildcard' }] };
    }
    if (isNameFirst(s.codePointAt(this.i))) return { descendant: true, selectors: [this.shorthand()] };
    if (isBlank(c)) this.fail('spaceAfterDot');
    if (isDigit(c)) this.digitName('..');
    return this.fail('expectedAfterDescendant');
  }

  /** `.0` or `.2nd`: a name can't start with a digit. */
  digitName(dots: string): never {
    const run = sticky(/[A-Za-z0-9_]*/y, this.s, this.i);
    const fix = /^\d+$/.test(run) && (run === '0' || run[0] !== '0') ? `${dots}[${run}]` : `${dots}['${run}']`;
    return this.fail('digitName', this.i, { text: run, fix });
  }

  /** member-name-shorthand: name-first then name-chars. */
  shorthand(): Selector {
    const s = this.s;
    const start = this.i;
    let c = s.codePointAt(this.i);
    while (isNameChar(c)) {
      this.i += c! > 0xffff ? 2 : 1;
      c = s.codePointAt(this.i);
    }
    // `first-name`: a dash can never follow a name, so it was meant as part of it.
    if (s[this.i] === '-' && (isNameChar(s.codePointAt(this.i + 1)) || s[this.i + 1] === '-')) {
      let end = this.i;
      for (let d = s.codePointAt(end); d !== undefined && (isNameChar(d) || d === 0x2d); d = s.codePointAt(end)) end += d > 0xffff ? 2 : 1;
      const name = s.slice(start, end);
      this.fail('quoteName', start, { text: name, fix: `['${name}']`, found: '-' });
    }
    return { kind: 'name', name: s.slice(start, this.i) };
  }

  /** `[` selector *( , selector ) `]`. */
  bracket(): Selector[] {
    const open = this.i;
    this.i++;
    this.enter();
    this.skip();
    if (this.s[this.i] === ']') this.fail('emptyBrackets', open);
    const selectors: Selector[] = [];
    for (;;) {
      selectors.push(this.selector());
      this.skip();
      const c = this.s[this.i];
      if (c === ',') {
        this.i++;
        this.skip();
        if (this.s[this.i] === ']') this.fail('trailingComma', this.i);
        continue;
      }
      if (c === ']') {
        this.i++;
        this.leave();
        return selectors;
      }
      this.misplacedOperator();
      this.fail('unclosedBracket', this.i, { open });
    }
  }

  selector(): Selector {
    const s = this.s;
    const c = s[this.i];
    if (c === "'" || c === '"') return { kind: 'name', name: this.string() };
    if (c === '*') {
      this.i++;
      return { kind: 'wildcard' };
    }
    if (c === '?') {
      this.i++;
      this.skip();
      return { kind: 'filter', expr: this.logical() };
    }
    if (c === '-' || c === '+' || c === ':' || isDigit(c)) return this.indexOrSlice();
    if (c === '(') this.fail('scriptExpression');
    if (c === '@' || c === '$') this.fail('missingQuestion');
    if (isNameFirst(s.codePointAt(this.i))) {
      let end = this.i;
      for (let d = s.codePointAt(end); isNameChar(d) || d === 0x2d; d = s.codePointAt(end)) end += d! > 0xffff ? 2 : 1;
      const name = s.slice(this.i, end);
      this.fail('unquotedName', this.i, { text: name, fix: `['${name}']` });
    }
    return this.fail('expectedSelector');
  }

  indexOrSlice(): Selector {
    const startsInt = () => {
      const c = this.s[this.i];
      return c === '-' || c === '+' || isDigit(c);
    };
    const first = this.s[this.i] === ':' ? null : this.int();
    this.skip();
    if (this.s[this.i] !== ':') return { kind: 'index', index: first! };
    this.i++;
    this.skip();
    const end = startsInt() ? this.int() : null;
    this.skip();
    let step: number | null = null;
    if (this.s[this.i] === ':') {
      this.i++;
      this.skip();
      step = startsInt() ? this.int() : null;
    }
    return { kind: 'slice', start: first, end, step };
  }

  /** int = "0" / ["-"] DIGIT1 *DIGIT, within ±(2^53 − 1). */
  int(): number {
    const start = this.i;
    const text = sticky(INT_RUN, this.s, start);
    if (!/^(?:0|-?[1-9][0-9]*)$/.test(text)) this.fail('badInt', start, { text: text || this.found(start) });
    const n = Number(text);
    if (Math.abs(n) > MAX_INT) this.fail('intRange', start, { text });
    this.i += text.length;
    return n;
  }

  /** A string literal in single or double quotes, with the RFC's escapes; returns its value. */
  string(): string {
    const s = this.s;
    const quote = s[this.i];
    const open = this.i;
    this.i++;
    let out = '';
    for (;;) {
      if (this.i >= s.length) this.fail('unclosedString', this.i, { open, text: quote });
      const c = s[this.i];
      if (c === quote) {
        this.i++;
        return out;
      }
      if (c === '\\') {
        out += this.escape(quote);
        continue;
      }
      const code = c.charCodeAt(0);
      if (code < 0x20) this.fail('controlChar');
      if (code >= 0xd800 && code <= 0xdfff) {
        const low = s.charCodeAt(this.i + 1);
        if (code > 0xdbff || !(low >= 0xdc00 && low <= 0xdfff)) this.fail('loneSurrogate', this.i, { text: `\\u${code.toString(16).toUpperCase()}` });
        out += s.slice(this.i, this.i + 2);
        this.i += 2;
        continue;
      }
      out += c;
      this.i++;
    }
  }

  escape(quote: string): string {
    const s = this.s;
    const at = this.i;
    const e = s[at + 1];
    const simple: Record<string, string> = { b: '\b', f: '\f', n: '\n', r: '\r', t: '\t', '/': '/', '\\': '\\' };
    if (e === quote) {
      this.i += 2;
      return quote;
    }
    if (e !== undefined && simple[e] !== undefined) {
      this.i += 2;
      return simple[e];
    }
    if (e !== 'u') this.fail('badEscape', at, { text: `\\${e ?? ''}` });
    const hex = (from: number) => (/^[0-9a-fA-F]{4}$/.test(s.slice(from, from + 4)) ? parseInt(s.slice(from, from + 4), 16) : -1);
    const code = hex(at + 2);
    if (code < 0) this.fail('badEscape', at, { text: s.slice(at, at + 6) });
    if (code >= 0xdc00 && code <= 0xdfff) this.fail('loneSurrogate', at, { text: s.slice(at, at + 6) });
    if (code >= 0xd800 && code <= 0xdbff) {
      const low = s.slice(at + 6, at + 8) === '\\u' ? hex(at + 8) : -1;
      if (!(low >= 0xdc00 && low <= 0xdfff)) this.fail('loneSurrogate', at, { text: s.slice(at, at + 6) });
      this.i += 12;
      return String.fromCharCode(code, low);
    }
    this.i += 6;
    return String.fromCharCode(code);
  }

  // --- Filters -------------------------------------------------------------------------------------------------

  /** logical-or-expr; `first` is an and-expression already read. */
  logical(first?: Logical): Logical {
    this.enter();
    const items = [first ?? this.and()];
    for (;;) {
      const save = this.i;
      this.skip();
      if (this.s.startsWith('||', this.i)) {
        this.i += 2;
        this.skip();
        items.push(this.and());
        continue;
      }
      this.i = save;
      break;
    }
    this.leave();
    return items.length === 1 ? items[0] : { kind: 'or', items };
  }

  and(first?: Logical): Logical {
    const items = [first ?? this.basic()];
    for (;;) {
      const save = this.i;
      this.skip();
      if (this.s.startsWith('&&', this.i)) {
        this.i += 2;
        this.skip();
        items.push(this.basic());
        continue;
      }
      this.i = save;
      break;
    }
    return items.length === 1 ? items[0] : { kind: 'and', items };
  }

  /** paren-expr, comparison-expr or test-expr. */
  basic(): Logical {
    const s = this.s;
    const start = this.i;
    if (s[this.i] === '!') {
      this.i++;
      this.skip();
      if (s[this.i] === '(') {
        const inner = this.paren();
        this.noComparisonAfter('compareTest', start);
        return { kind: 'not', expr: inner };
      }
      const operand = this.operand();
      this.noComparisonAfter('notComparison', start);
      return { kind: 'not', expr: this.test(operand) };
    }
    if (s[this.i] === '(') {
      const inner = this.paren();
      this.noComparisonAfter('compareTest', start);
      return inner;
    }
    return this.afterOperand(this.operand());
  }

  /** A comparison when an operator follows `left`, else `left` as a test. */
  afterOperand(left: Parsed): Logical {
    const save = this.i;
    this.skip();
    const opAt = this.i;
    const op = this.compareOp();
    if (!op) {
      this.misplacedOperator();
      this.i = save;
      return this.test(left);
    }
    if ((op === '==' || op === '!=') && this.s[this.i] === '=') this.fail('tripleEquals', opAt, { text: `${op}=`, fix: op });
    this.skip();
    const right = this.operand();
    this.comparable(left);
    this.comparable(right);
    const after = this.i;
    this.skip();
    if (this.peekCompareOp()) this.fail('chainedComparison');
    this.i = after;
    return { kind: 'compare', op, left: left.operand, right: right.operand };
  }

  paren(): Logical {
    const open = this.i;
    this.i++;
    this.skip();
    const inner = this.logical();
    this.skip();
    if (this.s[this.i] !== ')') {
      this.misplacedOperator();
      this.fail('unclosedParen', this.i, { open });
    }
    this.i++;
    return inner;
  }

  peekCompareOp(): CompareOp | null {
    const two = this.s.slice(this.i, this.i + 2);
    if (two === '==' || two === '!=' || two === '<=' || two === '>=') return two;
    const one = this.s[this.i];
    return one === '<' || one === '>' ? one : null;
  }

  compareOp(): CompareOp | null {
    const op = this.peekCompareOp();
    if (op) this.i += op.length;
    return op;
  }

  /** After a parenthesised test or a negation, a comparison operator is an error. */
  noComparisonAfter(code: QueryErrorCode, start: number) {
    const save = this.i;
    this.skip();
    if (this.peekCompareOp()) this.fail(code, start);
    this.i = save;
  }

  /** Operators from other JSONPath flavours, or a single = & |, where an operator would go. */
  misplacedOperator() {
    const s = this.s;
    const at = this.i;
    const c = s[at];
    if (c === '=' && s[at + 1] === '~') this.fail('regexOperator');
    if (c === '=' && s[at + 1] !== '=') this.fail('singleEquals');
    if (c === '&' && s[at + 1] !== '&') this.fail('singleAnd');
    if (c === '|' && s[at + 1] !== '|') this.fail('singlePipe');
    const word = sticky(WORD, s, at).toLowerCase();
    if (word === 'and' || word === 'or' || word === 'not') this.fail('logicWord', at, { text: sticky(WORD, s, at) });
  }

  /** An operand used as a test: a query (exists) or a function of LogicalType or NodesType. */
  test(p: Parsed): Logical {
    const o = p.operand;
    if (o.kind === 'query') return { kind: 'exists', query: o.query };
    if (o.kind === 'call') {
      if (p.type === 'value') this.fail('testValue', p.start, { fn: o.call.name });
      return { kind: 'test', call: o.call };
    }
    return this.fail('literalTest', p.start);
  }

  /** A side of a comparison: a literal, a singular query or a function of ValueType. */
  comparable(p: Parsed) {
    const o = p.operand;
    if (o.kind === 'query' && !o.query.singular) this.fail('compareNotSingular', p.start, { text: this.s.slice(o.query.start, o.query.end) });
    if (o.kind === 'call' && p.type !== 'value') this.fail('compareLogical', p.start, { fn: o.call.name });
  }

  /** A literal, a query or a function call. */
  operand(): Parsed {
    const s = this.s;
    const start = this.i;
    const c = s[this.i];
    if (c === '@' || c === '$') return { operand: { kind: 'query', query: this.query() }, start };
    if (c === "'" || c === '"') return { operand: { kind: 'literal', value: { kind: 'literal', raw: JSON.stringify(this.string()) } }, start };
    if (c === '-' || isDigit(c) || (c === '.' && isDigit(s[this.i + 1]))) {
      const text = sticky(NUMBER, s, start);
      const next = s[start + text.length];
      if (!text || (next !== undefined && /[0-9A-Za-z_.]/.test(next))) this.fail('badNumber', start, { text: sticky(NUMBER_RUN, s, start) });
      this.i += text.length;
      return { operand: { kind: 'literal', value: { kind: 'literal', raw: text } }, start };
    }
    if (c !== undefined && (isAlpha(c.charCodeAt(0)) || c === '_')) {
      const word = sticky(WORD, s, start);
      this.i += word.length;
      if (s[this.i] === '(') return this.call(word, start);
      if (LITERALS.includes(word)) return { operand: { kind: 'literal', value: { kind: 'literal', raw: word } }, start };
      const lower = word.toLowerCase();
      if (LITERALS.includes(lower)) this.fail('literalCase', start, { text: word, fix: lower });
      if (lower === 'and' || lower === 'or' || lower === 'not') this.fail('logicWord', start, { text: word });
      let j = this.i;
      while (isBlank(s[j])) j++;
      if (s[j] === '(' && j > this.i) this.fail('spaceBeforeParen', this.i, { fn: word });
      this.fail('bareWord', start, { text: word });
    }
    return this.fail('expectedOperand');
  }

  /** function-expr: the name was read, `(` is at `i`. */
  call(name: string, start: number): Parsed {
    if (!isFunction(name)) this.fail('unknownFunction', start, { fn: name });
    const sig = FUNCTIONS[name];
    const open = this.i;
    this.i++;
    this.enter();
    this.skip();
    const args: Parsed[] = [];
    if (this.s[this.i] !== ')') {
      for (;;) {
        args.push(this.argument());
        this.skip();
        if (this.s[this.i] !== ',') break;
        this.i++;
        this.skip();
      }
    }
    if (this.s[this.i] !== ')') {
      this.misplacedOperator();
      this.fail('unclosedParen', this.i, { open });
    }
    this.i++;
    this.leave();
    if (args.length !== sig.params.length) this.fail('arity', start, { fn: name, count: sig.params.length });
    args.forEach((arg, k) => this.checkArgument(name, sig.params[k], arg));
    if ((name === 'match' || name === 'search') && args[1].operand.kind === 'literal') this.checkPattern(name, args[1]);
    return { operand: { kind: 'call', call: { name, args: args.map((a) => a.operand) } }, start, type: sig.result };
  }

  /** function-argument: a literal, a query or a function on its own, else a logical expression. */
  argument(): Parsed {
    const start = this.i;
    const c = this.s[this.i];
    if (c === '!' || c === '(') return { operand: { kind: 'logical', expr: this.logical() }, start };
    const first = this.operand();
    const save = this.i;
    this.skip();
    const next = this.s[this.i];
    this.i = save;
    if (next === ',' || next === ')') return first;
    const expr = this.logical(this.and(this.afterOperand(first)));
    return { operand: { kind: 'logical', expr }, start };
  }

  checkArgument(fn: FnName, param: FnType, arg: Parsed) {
    const o = arg.operand;
    const at = arg.start;
    if (param === 'value') {
      if (o.kind === 'query' && !o.query.singular) this.fail('argNotSingular', at, { fn, text: this.s.slice(o.query.start, o.query.end) });
      if (o.kind === 'logical' || (o.kind === 'call' && arg.type !== 'value')) this.fail('argNotValue', at, { fn });
    } else if (param === 'nodes') {
      if (!(o.kind === 'query' || (o.kind === 'call' && arg.type === 'nodes'))) this.fail('argNotNodes', at, { fn });
    } else if (o.kind === 'literal' || (o.kind === 'call' && arg.type === 'value')) {
      this.fail('argNotLogical', at, { fn });
    }
  }

  /** A literal pattern that isn't I-Regexp matches nothing: worth a warning, not an error. */
  checkPattern(fn: string, arg: Parsed) {
    const v = arg.operand.kind === 'literal' ? arg.operand.value : null;
    if (v?.kind !== 'literal' || v.raw[0] !== '"') return;
    const pattern = JSON.parse(v.raw) as string;
    const t = translateIRegexp(pattern);
    if (!t.ok) this.warnings.push({ code: 'badRegex', at: arg.start, fn, offset: t.at, hint: t.hint });
    else {
      try {
        new RegExp(t.source, 'u');
      } catch {
        this.warnings.push({ code: 'badRegex', at: arg.start, fn, offset: 0 });
      }
    }
  }
}

/** Parses `text` as a JSONPath query (RFC 9535). */
export function parseQuery(text: string): ParseResult {
  const p = new Parser(text);
  try {
    if (!text.trim()) p.fail('empty', 0);
    if (isBlank(text[0])) p.fail('leadingSpace', 0);
    const c = text[0];
    if (c === '@') p.fail('currentOutsideFilter', 0);
    if (c !== '$') {
      const fix = c === '.' || c === '[' ? `$${text}` : isNameFirst(text.codePointAt(0)) ? `$.${text}` : undefined;
      p.fail('noRoot', 0, { fix });
    }
    const query = p.query();
    if (p.i < text.length) {
      if (!text.slice(p.i).trim()) p.fail('trailingSpace', p.i);
      p.skip();
      p.fail('expectedSegment');
    }
    return { ok: true, query, warnings: p.warnings };
  } catch (e) {
    if (!(e instanceof Fail)) throw e;
    return { ok: false, error: e.error };
  }
}

/** Uses match() or search(), whose patterns could run for a long time. */
export function usesRegex(text: string): boolean {
  return /\b(?:match|search)\(/.test(text);
}
