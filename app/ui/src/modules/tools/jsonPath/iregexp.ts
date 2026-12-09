// I-Regexp (RFC 9485), the regular expressions of JSONPath's match() and search(), checked against its grammar and
// written as a JavaScript RegExp with the `u` flag (never `v`, which older WebKit can't parse) the way RFC 9485 §5.3
// maps it: `.` becomes [^\n\r] and the rest is kept (groups just don't capture). Like that mapping, and the JSONPath
// compliance suite, a ^ or $ ends up as an anchor, which match() makes redundant and search() honours.

/** Why a pattern isn't I-Regexp, when it is a feature of other flavours people reach for. */
export type RegexHint =
  | { kind: 'shorthand'; text: string; fix: string }
  | { kind: 'boundary'; text: string }
  | { kind: 'group' }
  | { kind: 'backref'; text: string }
  | { kind: 'lazy' };

export type Translation =
  /** `source`: the JavaScript pattern, not anchored. */
  | { ok: true; source: string }
  | { ok: false; at: number; hint?: RegexHint };

const SHORTHANDS: Record<string, string> = {
  d: '[0-9]',
  D: '[^0-9]',
  w: '[a-zA-Z0-9_]',
  W: '[^a-zA-Z0-9_]',
  s: '[ \\t\\n\\r]',
  S: '[^ \\t\\n\\r]',
};

/** The escapes I-Regexp has for one character (SingleCharEsc). */
const SINGLE_ESCAPES = '()*+-.?[\\]^nrt{|}';
/** General categories \p{…} accepts (IsCategory). */
const CATEGORIES = new Set(
  'L Ll Lm Lo Lt Lu M Mc Me Mn N Nd Nl No P Pc Pd Pe Pf Pi Po Ps Z Zl Zp Zs S Sc Sk Sm So C Cc Cf Cn Co'.split(' '),
);

class Invalid extends Error {
  constructor(
    readonly at: number,
    readonly hint?: RegexHint,
  ) {
    super('invalid I-Regexp');
  }
}

const isSurrogate = (c: number) => c >= 0xd800 && c <= 0xdfff;

/** Checks `pattern` against RFC 9485 and writes it for JavaScript. */
export function translateIRegexp(pattern: string): Translation {
  const p = pattern;
  let i = 0;
  let out = '';

  /** The code point at `i` as a string (a whole surrogate pair); a lone surrogate isn't allowed. */
  const char = (): string => {
    const c = p.codePointAt(i);
    if (c === undefined || isSurrogate(c)) throw new Invalid(i);
    return String.fromCodePoint(c);
  };

  /** `\p{…}` or `\P{…}` at `i`. */
  const category = (): string => {
    const close = p.indexOf('}', i + 3);
    if (p[i + 2] !== '{' || close < 0 || !CATEGORIES.has(p.slice(i + 3, close))) throw new Invalid(i);
    const text = p.slice(i, close + 1);
    i = close + 1;
    return text;
  };

  /** An escape other than \p / \P, outside or inside a class. */
  const singleEscape = (inClass: boolean): string => {
    const e = p[i + 1];
    if (e !== undefined && SINGLE_ESCAPES.includes(e)) {
      i += 2;
      if (e === 'n' || e === 'r' || e === 't') return `\\${e}`;
      // With the `u` flag JavaScript accepts \- only in a class.
      if (e === '-' && !inClass) return '-';
      return `\\${e}`;
    }
    if (e !== undefined && SHORTHANDS[e]) throw new Invalid(i, { kind: 'shorthand', text: `\\${e}`, fix: SHORTHANDS[e] });
    if (e === 'b' || e === 'B') throw new Invalid(i, { kind: 'boundary', text: `\\${e}` });
    if (e !== undefined && e >= '1' && e <= '9') throw new Invalid(i, { kind: 'backref', text: `\\${e}` });
    throw new Invalid(i);
  };

  const charClass = () => {
    i++; // [
    out += '[';
    if (p[i] === '^') {
      out += '^';
      i++;
    }
    let first = true;
    if (p[i] === '-') {
      out += '\\-';
      i++;
      first = false;
    }
    /** One class character (CCchar), written for JavaScript. */
    const ccChar = (): string => {
      if (p[i] === '\\') {
        if (p[i + 1] === 'p' || p[i + 1] === 'P') throw new Invalid(i);
        return singleEscape(true);
      }
      const c = p[i];
      if (c === undefined || c === '-' || c === '[' || c === ']') throw new Invalid(i);
      const ch = char();
      i += ch.length;
      return ch;
    };
    for (;;) {
      if (p[i] === ']') {
        if (first) throw new Invalid(i); // [] and [^] hold nothing
        i++;
        out += ']';
        return;
      }
      if (p[i] === '-') {
        // Only as the last character, before ].
        if (p[i + 1] !== ']') throw new Invalid(i);
        out += '\\-';
        i++;
        first = false;
        continue;
      }
      if (p[i] === '\\' && (p[i + 1] === 'p' || p[i + 1] === 'P')) {
        out += category();
      } else {
        out += ccChar();
        if (p[i] === '-' && p[i + 1] !== ']' && p[i + 1] !== undefined) {
          i++;
          out += `-${ccChar()}`;
        }
      }
      first = false;
    }
  };

  const quantifier = (): boolean => {
    const c = p[i];
    if (c === '*' || c === '+' || c === '?') {
      out += c;
      i++;
      return true;
    }
    if (c !== '{') return false;
    const m = /\{(\d+)(,(\d*))?\}/y;
    m.lastIndex = i;
    const found = m.exec(p);
    if (!found) throw new Invalid(i);
    out += found[0];
    i += found[0].length;
    return true;
  };

  const atom = (depth: number) => {
    const c = p[i];
    if (c === '(') {
      if (p[i + 1] === '?') throw new Invalid(i, { kind: 'group' });
      i++;
      out += '(?:';
      alternatives(depth + 1);
      if (p[i] !== ')') throw new Invalid(i);
      i++;
      out += ')';
    } else if (c === '[') charClass();
    else if (c === '.') {
      out += '[^\\n\\r]';
      i++;
    } else if (c === '\\') {
      out += p[i + 1] === 'p' || p[i + 1] === 'P' ? category() : singleEscape(false);
    } else if (c === ')' || c === '*' || c === '+' || c === '?' || c === '{' || c === '}' || c === ']' || c === '|') {
      throw new Invalid(i);
    } else {
      const ch = char();
      i += ch.length;
      out += ch;
    }
  };

  const alternatives = (depth: number) => {
    if (depth > 200) throw new Invalid(i);
    for (;;) {
      while (i < p.length && p[i] !== '|' && p[i] !== ')') {
        atom(depth);
        if (quantifier()) {
          const next = p[i];
          if (next === '?' || next === '+' || next === '*' || next === '{') throw new Invalid(i, { kind: 'lazy' });
        }
      }
      if (p[i] !== '|') return;
      out += '|';
      i++;
    }
  };

  try {
    alternatives(0);
    if (i < p.length) throw new Invalid(i); // a ) with no (
    return { ok: true, source: out };
  } catch (e) {
    if (!(e instanceof Invalid)) throw e;
    return { ok: false, at: e.at, hint: e.hint };
  }
}

const cache = new Map<string, RegExp | null>();

/**
 * `pattern` as a RegExp: matching the whole string (match()) or anywhere in it (search()). Null when it isn't a valid
 * I-Regexp, which per RFC 9535 makes the function false rather than an error.
 */
export function compileIRegexp(pattern: string, whole: boolean): RegExp | null {
  const key = `${whole ? 'm' : 's'}${pattern}`;
  const known = cache.get(key);
  if (known !== undefined) return known;
  const t = translateIRegexp(pattern);
  let re: RegExp | null = null;
  if (t.ok) {
    try {
      re = new RegExp(whole ? `^(?:${t.source})$` : t.source, 'u');
    } catch {
      re = null; // e.g. {3,1} or [z-a]: valid by the grammar, not as a regular expression
    }
  }
  if (cache.size > 500) cache.clear();
  cache.set(key, re);
  return re;
}
