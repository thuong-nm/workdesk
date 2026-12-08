// The Regular Expression tool's engine: runs a JavaScript RegExp over a text and reports every match with its
// groups, and the text with the matches replaced. It is the browser's own engine (ECMAScript syntax), so what works
// here works in JavaScript. Pure: it runs the same in the worker (regex.worker.ts) and inline where there is none.

/** The flags the tool offers, in the order JavaScript writes them (`/…/gimsuvy`). `d` is only used inside. */
export const FLAG_ORDER = ['g', 'i', 'm', 's', 'u', 'v', 'y'] as const;
export type Flag = (typeof FLAG_ORDER)[number];

function engineHas(flag: string): boolean {
  try {
    new RegExp('', flag);
    return true;
  } catch {
    return false;
  }
}

/** The flags this engine knows: `v` (2023) is missing from older webviews. */
export const FLAGS: readonly Flag[] = FLAG_ORDER.filter(engineHas);
/** `d` gives each group's position; without it the table shows the values only. */
const INDICES = engineHas('d');

/** `flags` cleaned: known flags only, each once, in order; `u` and `v` exclude each other (`v` stays). */
export function normalizeFlags(flags: string): string {
  const on = FLAGS.filter((f) => flags.includes(f));
  return (on.includes('v') ? on.filter((f) => f !== 'u') : on).join('');
}

/** `flags` with `flag` on or off; turning `u` on turns `v` off, and the other way round. */
export function toggleFlag(flags: string, flag: Flag, on: boolean): string {
  let next = normalizeFlags(flags).replace(flag, '');
  if (on) {
    if (flag === 'u') next = next.replace('v', '');
    if (flag === 'v') next = next.replace('u', '');
    next += flag;
  }
  return normalizeFlags(next);
}

/** More matches than this are not listed: the run stops there (the replacement still covers the whole text). */
export const MAX_MATCHES = 10_000;

export interface RegexInput {
  pattern: string;
  /** Any of FLAG_ORDER, in any order. */
  flags: string;
  text: string;
  /** With `$1`, `$<name>`, `$&`, `` $` ``, `$'`, `$$`, as String.prototype.replace reads it. */
  replacement: string;
}

export interface Group {
  /** 1-based, as `$1` names it. */
  number: number;
  /** For `(?<name>…)`. */
  name?: string;
  /** What it captured; `undefined` when it took no part in the match (`(a)|b` matching "b"). */
  value?: string;
  /** Its offset in the text, when the engine reports it (the `d` flag) and it took part. */
  index?: number;
}

export interface Match {
  /** Offsets in the text (UTF-16 code units, as JavaScript counts): `end` is after the last character. */
  index: number;
  end: number;
  text: string;
  /** 1-based, of `index`. */
  line: number;
  column: number;
  groups: Group[];
}

export type RegexResult =
  | {
      ok: true;
      matches: Match[];
      /** More than MAX_MATCHES matched: the list stops there. */
      truncated: boolean;
      /** The text with the matches replaced (all of them with `g`, the first one without). */
      replaced: string;
      /** With `g`: every match; without, JavaScript stops at the first one. */
      global: boolean;
    }
  /** `syntax`: the expression is not valid (the engine's message); `failed`: it could not run (out of memory…). */
  | { ok: false; error: 'syntax' | 'failed'; message: string };

/** What the main thread sends the worker, and what comes back; `id` tells a stale answer from the current one. */
export interface RegexRequest {
  id: number;
  input: RegexInput;
}
export interface RegexResponse {
  id: number;
  result: RegexResult;
}

/**
 * The names of a valid `pattern`'s capturing groups, by number (`[0]` is group 1; `undefined`: unnamed). It counts
 * the `(` that open a group: not an escaped one, not one in a character class (`v` mode nests classes), not
 * `(?:`, `(?=`, `(?!`, `(?<=`, `(?<!` or a modifier group.
 */
export function groupNames(pattern: string, unicodeSets: boolean): (string | undefined)[] {
  const names: (string | undefined)[] = [];
  let classDepth = 0;
  for (let i = 0; i < pattern.length; i++) {
    const c = pattern[i];
    if (c === '\\') {
      i++;
      continue;
    }
    if (classDepth > 0) {
      if (c === ']') classDepth--;
      else if (c === '[' && unicodeSets) classDepth++;
      continue;
    }
    if (c === '[') classDepth = 1;
    else if (c === '(') {
      if (pattern[i + 1] !== '?') names.push(undefined);
      else if (pattern[i + 2] === '<' && pattern[i + 3] !== '=' && pattern[i + 3] !== '!') {
        const close = pattern.indexOf('>', i + 3);
        names.push(pattern.slice(i + 3, close < 0 ? undefined : close));
      }
    }
  }
  return names;
}

/** Line and column (1-based) of offsets given in increasing order, reading the text once. */
function lineCounter(text: string) {
  let line = 1;
  let start = 0;
  let nextBreak = text.indexOf('\n');
  return (at: number) => {
    while (nextBreak >= 0 && nextBreak < at) {
      line++;
      start = nextBreak + 1;
      nextBreak = text.indexOf('\n', start);
    }
    return { line, column: at - start + 1 };
  };
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Runs the expression over the text: its matches (at most MAX_MATCHES) and the replaced text, or why it can't. */
export function runRegex({ pattern, flags, text, replacement }: RegexInput): RegexResult {
  const clean = normalizeFlags(flags);
  let re: RegExp;
  try {
    re = new RegExp(pattern, INDICES ? `${clean}d` : clean);
  } catch (e) {
    return { ok: false, error: 'syntax', message: message(e) };
  }
  try {
    const names = groupNames(pattern, clean.includes('v'));
    const at = lineCounter(text);
    const matches: Match[] = [];
    let truncated = false;
    const add = (m: RegExpMatchArray) => {
      const index = m.index ?? 0;
      const groups: Group[] = [];
      for (let n = 1; n < m.length; n++) {
        groups.push({
          number: n,
          name: names.length === m.length - 1 ? names[n - 1] : undefined,
          value: m[n] as string | undefined,
          index: m.indices?.[n]?.[0],
        });
      }
      matches.push({ index, end: index + m[0].length, text: m[0], ...at(index), groups });
    };
    if (re.global) {
      // matchAll steps over an empty match the way JavaScript does (by a whole code point with u or v).
      for (const m of text.matchAll(re)) {
        if (matches.length === MAX_MATCHES) {
          truncated = true;
          break;
        }
        add(m);
      }
    } else {
      const m = re.exec(text);
      if (m) add(m);
    }
    const replaced = text.replace(new RegExp(pattern, clean), replacement);
    return { ok: true, matches, truncated, replaced, global: re.global };
  } catch (e) {
    return { ok: false, error: 'failed', message: message(e) };
  }
}
