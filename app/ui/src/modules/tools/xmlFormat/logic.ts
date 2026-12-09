// XML formatting without a library: one linear pass reads the text into a light tree that keeps every piece as
// written (attribute values with their quotes, text with its entities, comments, CDATA, the DOCTYPE with its internal
// subset), checking well-formedness on the way. The printers then change only the whitespace between tags: an
// element that holds text keeps its content exactly (mixed content included), and so does one under
// xml:space="preserve", because whitespace there is part of the data.
import { position } from '../lib/text';

export type Indent = '2' | '4' | 'tab';

export interface XmlAttr {
  name: string;
  /** The value between the quotes, entities as written. */
  value: string;
  quote: '"' | "'";
}

export interface XmlElement {
  kind: 'element';
  name: string;
  attrs: XmlAttr[];
  selfClosing: boolean;
  children: XmlNode[];
  /** Where its content starts and ends in the source (between the start and end tags). */
  contentStart: number;
  contentEnd: number;
  /** Holds text other than whitespace, or CDATA: its content is data, printed as written. */
  hasText: boolean;
  /** Under xml:space="preserve", its own or inherited. */
  preserve: boolean;
}

export type XmlNode =
  | XmlElement
  | { kind: 'text'; raw: string }
  /** As written, delimiters included. */
  | { kind: 'cdata' | 'comment' | 'pi' | 'decl' | 'doctype'; raw: string };

export interface XmlDocument {
  source: string;
  /** What is outside the root element (declaration, DOCTYPE, comments, processing instructions) and the root. */
  nodes: XmlNode[];
  elements: number;
}

/** Why the text is not well-formed XML; the view words it (S.tool.xmlFormat.errors). */
export type XmlErrorCode =
  | 'empty'
  | 'noRoot'
  | 'textBeforeRoot'
  | 'textAfterRoot'
  | 'secondRoot'
  | 'mismatch'
  | 'notClosedBefore'
  | 'closeWithoutOpen'
  | 'unclosedElement'
  | 'badTagStart'
  | 'unclosedTag'
  | 'badSlash'
  | 'badCloseTag'
  | 'closeTagJunk'
  | 'badAttrName'
  | 'attrNeedsSpace'
  | 'attrNoValue'
  | 'unquotedAttr'
  | 'unclosedAttrValue'
  | 'duplicateAttr'
  | 'ltInAttr'
  | 'badEntity'
  | 'badCharRef'
  | 'cdataEndInText'
  | 'unclosedComment'
  | 'doubleHyphen'
  | 'unclosedCdata'
  | 'cdataOutsideRoot'
  | 'unclosedPi'
  | 'badPi'
  | 'declNotFirst'
  | 'badMarkup'
  | 'unclosedDoctype'
  | 'doctypePlace'
  | 'tooDeep';

export interface XmlError {
  code: XmlErrorCode;
  /** 1-based line and column of the character at fault. */
  line: number;
  column: number;
  /** The element or attribute concerned (a tag's start, "<item" or "</item", for `unclosedTag`). */
  name?: string;
  /** The other name: the closing tag's, for a mismatch; the text found, for a bad start. */
  other?: string;
  /** For a mismatch: the line where the open element starts. */
  openLine?: number;
}

export type ParseResult = { ok: true; doc: XmlDocument } | { ok: false; error: XmlError };

/** Deeper than this is refused rather than risk the call stack when printing. */
export const MAX_DEPTH = 1000;

class Fail extends Error {
  constructor(
    readonly code: XmlErrorCode,
    readonly at: number,
    readonly subject?: string,
    readonly other?: string,
    readonly openAt?: number,
  ) {
    super(code);
  }
}

// Names as XML 1.0 (fifth edition) defines them.
const NAME_START =
  'A-Za-z_:\\u00C0-\\u00D6\\u00D8-\\u00F6\\u00F8-\\u02FF\\u0370-\\u037D\\u037F-\\u1FFF\\u200C\\u200D\\u2070-\\u218F' +
  '\\u2C00-\\u2FEF\\u3001-\\uD7FF\\uF900-\\uFDCF\\uFDF0-\\uFFFD\\u{10000}-\\u{EFFFF}';
const NAME_CHAR = `${NAME_START}\\-.0-9\\u00B7\\u0300-\\u036F\\u203F\\u2040`;
// XML's name characters include joiners (U+200C, U+200D) and combining marks on purpose.
// eslint-disable-next-line no-misleading-character-class
const NAME = new RegExp(`[${NAME_START}][${NAME_CHAR}]*`, 'uy');
/** An entity or character reference, from its `&` to its `;`. */
// eslint-disable-next-line no-misleading-character-class
const REF = new RegExp(`&(?:#[0-9]+|#x[0-9a-fA-F]+|[${NAME_START}][${NAME_CHAR}]*);`, 'uy');

const isSpace = (c: string | undefined) => c === ' ' || c === '\n' || c === '\t' || c === '\r';
const BLANK = /^[ \t\r\n]*$/;
const isBlank = (s: string) => BLANK.test(s);

/** A character XML allows (its `Char` production). */
const isXmlChar = (c: number) =>
  c === 0x9 || c === 0xa || c === 0xd || (c >= 0x20 && c <= 0xd7ff) || (c >= 0xe000 && c <= 0xfffd) || (c >= 0x10000 && c <= 0x10ffff);

/** The name starting at `at` in `src`, or `null`. */
function nameAt(src: string, at: number): string | null {
  NAME.lastIndex = at;
  return NAME.exec(src)?.[0] ?? null;
}

/** Throws on an `&` in `chunk` (which starts at offset `from`) that isn't a well-formed reference. */
function checkRefs(chunk: string, from: number) {
  for (let a = chunk.indexOf('&'); a >= 0; a = chunk.indexOf('&', a + 1)) {
    REF.lastIndex = a;
    const ref = REF.exec(chunk)?.[0];
    if (!ref) throw new Fail('badEntity', from + a);
    if (ref[1] === '#') {
      const code = ref[2] === 'x' ? parseInt(ref.slice(3, -1), 16) : parseInt(ref.slice(2, -1), 10);
      if (!isXmlChar(code)) throw new Fail('badCharRef', from + a, undefined, ref);
    }
  }
}

function parse(src: string): XmlDocument {
  const n = src.length;
  // A byte order mark is not part of the document.
  let i = src.charCodeAt(0) === 0xfeff ? 1 : 0;
  if (isBlank(src.slice(i))) throw new Fail('empty', 0);

  const nodes: XmlNode[] = [];
  const stack: XmlElement[] = [];
  /** Where each open element's start tag begins. */
  const starts: number[] = [];
  let rootSeen = false;
  let rootDone = false;
  let doctypeSeen = false;
  let elements = 0;

  const parent = () => stack[stack.length - 1] as XmlElement | undefined;
  const add = (node: XmlNode) => {
    const p = parent();
    if (p) p.children.push(node);
    else nodes.push(node);
  };

  const text = (from: number, to: number) => {
    const raw = src.slice(from, to);
    const blank = isBlank(raw);
    const p = parent();
    if (!p) {
      if (blank) return; // whitespace between the top-level pieces is layout
      const at = from + raw.search(/[^ \t\r\n]/);
      throw new Fail(rootDone ? 'textAfterRoot' : 'textBeforeRoot', at);
    }
    checkRefs(raw, from);
    const end = raw.indexOf(']]>');
    if (end >= 0) throw new Fail('cdataEndInText', from + end);
    p.children.push({ kind: 'text', raw });
    if (!blank) p.hasText = true;
  };

  const instruction = () => {
    const close = src.indexOf('?>', i + 2);
    if (close < 0) throw new Fail('unclosedPi', i);
    const target = nameAt(src, i + 2);
    const after = i + 2 + (target?.length ?? 0);
    if (!target || (after !== close && !isSpace(src[after]))) throw new Fail('badPi', i);
    const raw = src.slice(i, close + 2);
    if (target.toLowerCase() === 'xml') {
      // Only whitespace may come before the declaration (strictly, nothing may; a pasted blank line is forgiven).
      if (target !== 'xml' || nodes.length > 0 || rootSeen) throw new Fail('declNotFirst', i);
      nodes.push({ kind: 'decl', raw });
    } else add({ kind: 'pi', raw });
    i = close + 2;
  };

  const comment = () => {
    const close = src.indexOf('-->', i + 4);
    if (close < 0) throw new Fail('unclosedComment', i);
    // "--" inside, or a "-" right before "-->" (which makes "--" with it).
    const hyphens = src.indexOf('--', i + 4);
    if (hyphens < close) throw new Fail('doubleHyphen', hyphens);
    add({ kind: 'comment', raw: src.slice(i, close + 3) });
    i = close + 3;
  };

  const cdata = () => {
    const p = parent();
    if (!p) throw new Fail('cdataOutsideRoot', i);
    const close = src.indexOf(']]>', i + 9);
    if (close < 0) throw new Fail('unclosedCdata', i);
    p.children.push({ kind: 'cdata', raw: src.slice(i, close + 3) });
    p.hasText = true;
    i = close + 3;
  };

  const doctype = () => {
    if (doctypeSeen || rootSeen) throw new Fail('doctypePlace', i);
    let j = i + 9;
    let subset = false;
    // Quoted strings may hold ">" or "]"; so may comments and processing instructions in the internal subset.
    for (;;) {
      if (j >= n) throw new Fail('unclosedDoctype', i);
      const c = src[j];
      let skipTo = -1;
      if (c === '"' || c === "'") skipTo = src.indexOf(c, j + 1) + 1;
      else if (subset && src.startsWith('<!--', j)) skipTo = src.indexOf('-->', j + 4) + 3;
      else if (subset && src.startsWith('<?', j)) skipTo = src.indexOf('?>', j + 2) + 2;
      else if (c === '[' && !subset) subset = true;
      else if (c === ']' && subset) subset = false;
      else if (c === '>' && !subset) break;
      if (skipTo === -1) j++;
      else if (skipTo <= j) throw new Fail('unclosedDoctype', i);
      else j = skipTo;
    }
    nodes.push({ kind: 'doctype', raw: src.slice(i, j + 1) });
    doctypeSeen = true;
    i = j + 1;
  };

  const closeTag = () => {
    const name = nameAt(src, i + 2);
    if (!name) throw new Fail('badCloseTag', i);
    let j = i + 2 + name.length;
    while (isSpace(src[j])) j++;
    if (j >= n) throw new Fail('unclosedTag', i, `</${name}`);
    if (src[j] !== '>') throw new Fail('closeTagJunk', j, name);
    const open = parent();
    if (!open) throw new Fail('closeWithoutOpen', i, name);
    if (open.name !== name) {
      const openAt = starts[starts.length - 1];
      const deeper = stack.some((e) => e.name === name);
      throw new Fail(deeper ? 'notClosedBefore' : 'mismatch', i, open.name, name, openAt);
    }
    open.contentEnd = i;
    stack.pop();
    starts.pop();
    if (stack.length === 0) rootDone = true;
    i = j + 1;
  };

  const openTag = () => {
    const name = nameAt(src, i + 1);
    if (!name) throw new Fail('badTagStart', i, undefined, src[i + 1]);
    if (rootDone && stack.length === 0) throw new Fail('secondRoot', i, name);
    let j = i + 1 + name.length;
    const attrs: XmlAttr[] = [];
    let names: Set<string> | null = null;
    let selfClosing = false;
    for (;;) {
      const spaceAt = j;
      while (isSpace(src[j])) j++;
      if (j >= n || src[j] === '<') throw new Fail('unclosedTag', i, `<${name}`);
      const c = src[j];
      if (c === '>') {
        j++;
        break;
      }
      if (c === '/') {
        if (src[j + 1] !== '>') throw new Fail('badSlash', j);
        selfClosing = true;
        j += 2;
        break;
      }
      const attrAt = j;
      const attr = nameAt(src, j);
      if (!attr) throw new Fail('badAttrName', j, undefined, String.fromCodePoint(src.codePointAt(j) ?? 0));
      if (j === spaceAt) throw new Fail('attrNeedsSpace', j, attr);
      j += attr.length;
      while (isSpace(src[j])) j++;
      if (src[j] !== '=') throw new Fail(j >= n ? 'unclosedTag' : 'attrNoValue', j >= n ? i : attrAt, j >= n ? `<${name}` : attr);
      j++;
      while (isSpace(src[j])) j++;
      const quote = src[j];
      if (quote !== '"' && quote !== "'") throw new Fail(j >= n ? 'unclosedTag' : 'unquotedAttr', j >= n ? i : j, j >= n ? `<${name}` : attr);
      const close = src.indexOf(quote, j + 1);
      if (close < 0) throw new Fail('unclosedAttrValue', j, attr);
      const value = src.slice(j + 1, close);
      const lt = value.indexOf('<');
      if (lt >= 0) throw new Fail('ltInAttr', j + 1 + lt, attr);
      checkRefs(value, j + 1);
      // A handful of attributes are checked in place; a long list gets a set.
      const duplicate = names ? names.has(attr) : attrs.some((a) => a.name === attr);
      if (duplicate) throw new Fail('duplicateAttr', attrAt, attr);
      if (names) names.add(attr);
      else if (attrs.length >= 16) names = new Set([...attrs.map((a) => a.name), attr]);
      attrs.push({ name: attr, value, quote });
      j = close + 1;
    }
    const space = attrs.find((a) => a.name === 'xml:space')?.value;
    const el: XmlElement = {
      kind: 'element',
      name,
      attrs,
      selfClosing,
      children: [],
      contentStart: j,
      contentEnd: j,
      hasText: false,
      preserve: space === 'preserve' ? true : space === 'default' ? false : (parent()?.preserve ?? false),
    };
    add(el);
    elements++;
    rootSeen = true;
    if (selfClosing) {
      if (stack.length === 0) rootDone = true;
    } else {
      if (stack.length >= MAX_DEPTH) throw new Fail('tooDeep', i);
      stack.push(el);
      starts.push(i);
    }
    i = j;
  };

  while (i < n) {
    const lt = src.indexOf('<', i);
    const end = lt < 0 ? n : lt;
    if (end > i) {
      text(i, end);
      i = end;
      continue;
    }
    const c = src[i + 1];
    if (c === '?') instruction();
    else if (c === '!') {
      if (src.startsWith('<!--', i)) comment();
      else if (src.startsWith('<![CDATA[', i)) cdata();
      else if (src.startsWith('<!DOCTYPE', i)) doctype();
      else throw new Fail('badMarkup', i);
    } else if (c === '/') closeTag();
    else openTag();
  }
  if (stack.length) throw new Fail('unclosedElement', starts[starts.length - 1], stack[stack.length - 1].name);
  if (!rootSeen) throw new Fail('noRoot', 0);
  return { source: src, nodes, elements };
}

/** Reads `text` as an XML document, checking that it is well-formed. */
export function parseXml(text: string): ParseResult {
  try {
    return { ok: true, doc: parse(text) };
  } catch (e) {
    if (!(e instanceof Fail)) throw e;
    const { line, column } = position(text, e.at);
    const error: XmlError = { code: e.code, line, column };
    if (e.subject !== undefined) error.name = e.subject;
    if (e.other !== undefined) error.other = e.other;
    if (e.openAt !== undefined) error.openLine = position(text, e.openAt).line;
    return { ok: false, error };
  }
}

/** A start tag with its attributes in order, one space apart, each keeping its quotes. */
function startTag(el: XmlElement): string {
  let tag = `<${el.name}`;
  for (const a of el.attrs) tag += ` ${a.name}=${a.quote}${a.value}${a.quote}`;
  return tag + (el.selfClosing ? '/>' : '>');
}

const INDENT_UNIT: Record<Indent, string> = { '2': '  ', '4': '    ', tab: '\t' };

/**
 * Whether an element's content is data to keep exactly: it holds text (mixed content included), it is under
 * xml:space="preserve", or whitespace is all it holds (`<sep> </sep>`: the space is its value).
 */
const holdsData = (el: XmlElement) => el.preserve || el.hasText || (el.children.length === 1 && el.children[0].kind === 'text');

/**
 * One piece per line, indented by depth. An element holding data (see `holdsData`) is one piece, its content as
 * written; one holding only elements, comments and processing instructions loses the whitespace between them.
 */
function pretty(doc: XmlDocument, indent: Indent): string {
  const unit = INDENT_UNIT[indent];
  const pads = [''];
  const pad = (depth: number) => {
    while (pads.length <= depth) pads.push(pads[pads.length - 1] + unit);
    return pads[depth];
  };
  const out: string[] = [];
  const print = (node: XmlNode, depth: number) => {
    if (node.kind === 'text') return; // whitespace between tags: text that is data is printed with its element
    if (node.kind !== 'element') {
      out.push(pad(depth) + node.raw);
      return;
    }
    const open = startTag(node);
    if (node.selfClosing) {
      out.push(pad(depth) + open);
    } else if (holdsData(node)) {
      out.push(`${pad(depth)}${open}${doc.source.slice(node.contentStart, node.contentEnd)}</${node.name}>`);
    } else if (node.children.length === 0) {
      out.push(`${pad(depth)}${open}</${node.name}>`);
    } else {
      out.push(pad(depth) + open);
      for (const child of node.children) print(child, depth + 1);
      out.push(`${pad(depth)}</${node.name}>`);
    }
  };
  for (const node of doc.nodes) print(node, 0);
  return out.join('\n');
}

/**
 * Everything on one line: whitespace-only text between tags dropped, except where it is data (see `holdsData`, and
 * anywhere inside mixed content, where a space between two inline elements counts); comments kept or dropped.
 */
function minify(doc: XmlDocument, keepComments: boolean): string {
  const out: string[] = [];
  const print = (node: XmlNode, keepSpace: boolean, inMixed: boolean) => {
    switch (node.kind) {
      case 'text':
        if (keepSpace || !isBlank(node.raw)) out.push(node.raw);
        return;
      case 'comment':
        if (keepComments) out.push(node.raw);
        return;
      case 'element': {
        out.push(startTag(node));
        if (node.selfClosing) return;
        const mixed = inMixed || node.hasText;
        const keep = mixed || holdsData(node);
        for (const child of node.children) print(child, keep, mixed);
        out.push(`</${node.name}>`);
        return;
      }
      default:
        out.push(node.raw);
    }
  };
  for (const node of doc.nodes) print(node, false, false);
  return out.join('');
}

export type FormatOptions = { mode: 'format'; indent: Indent } | { mode: 'minify'; keepComments: boolean };

export type FormatResult = { ok: true; text: string; elements: number } | { ok: false; error: XmlError };

/** `text` formatted or minified, or why it isn't well-formed XML. */
export function formatXml(text: string, options: FormatOptions): FormatResult {
  const parsed = parseXml(text);
  if (!parsed.ok) return parsed;
  const out = options.mode === 'format' ? pretty(parsed.doc, options.indent) : minify(parsed.doc, options.keepComments);
  return { ok: true, text: out, elements: parsed.doc.elements };
}
