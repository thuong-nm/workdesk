// Text comparison in two steps, both with diff's Myers algorithm (`diffArrays`): lines first, then, at word or
// character granularity, the words or characters inside each changed block. Tokens are compared by a key (folded case,
// collapsed whitespace when those are ignored) and mapped back to the text by position, so each side always shows its
// own text: diff's `diffLines` / `diffWords` would give an unchanged part in the changed text's spelling, and the
// original side would show the other side's case. One deadline bounds the whole run; past it the line comparison
// gives up (the view says so), and a block's words are no longer compared (its lines are marked whole).
import { createTwoFilesPatch, diffArrays, type ArrayChange } from 'diff';

export type Granularity = 'line' | 'word' | 'char';

export interface CompareOptions {
  granularity: Granularity;
  /** Lines and words that differ only in the amount of whitespace (or in spaces at a line's ends) count as equal. */
  ignoreWhitespace: boolean;
  ignoreCase: boolean;
  /** How long the whole comparison may take. */
  timeoutMs: number;
}

export type PartKind = 'same' | 'added' | 'removed';

/** A run of text in one rendering of a block: unchanged, or only in one of the texts. */
export interface Part {
  kind: PartKind;
  text: string;
}

/** Lines equal in both texts (under the options: the two sides may still differ in case or spacing). */
export interface SameBlock {
  kind: 'same';
  /** 1-based number of the first line in each text. */
  oldStart: number;
  newStart: number;
  old: string[];
  new: string[];
}

/** Lines replaced: `removed` from the original, `added` in the changed text (either may be empty). */
export interface ChangeBlock {
  kind: 'change';
  oldStart: number;
  newStart: number;
  removed: string[];
  added: string[];
  /**
   * At word or character granularity, when both sides have lines and there was time: the changes inside the block,
   * as one stream (`inline`, unchanged parts in the changed text's spelling) and line by line for each side.
   */
  detail?: { inline: Part[]; left: Part[][]; right: Part[][] };
}

export type Block = SameBlock | ChangeBlock;

export type DiffResult =
  | {
      ok: true;
      blocks: Block[];
      /** Lines only in the changed text / only in the original. */
      added: number;
      removed: number;
      /** The two texts are the same string. */
      identical: boolean;
      /** Some changed blocks are marked by whole lines: too big, or out of time, to compare word by word. */
      coarse: boolean;
    }
  /** The texts differ too much to compare within the time. */
  | { ok: false; reason: 'timeout' };

/** A block's words are compared only below this many tokens (both sides together). */
export const MAX_DETAIL_TOKENS = 20_000;

/** The lines of `text`; a final line break ends the last line rather than starting an empty one. */
export function splitLines(text: string): string[] {
  if (text === '') return [];
  const lines = text.split(/\r\n|\n|\r/);
  if (lines[lines.length - 1] === '') lines.pop();
  return lines;
}

/** Token keys as small integers, so the diff compares numbers. */
class Interner {
  private ids = new Map<string, number>();
  get size(): number {
    return this.ids.size;
  }
  id(key: string): number {
    let id = this.ids.get(key);
    if (id === undefined) {
      id = this.ids.size;
      this.ids.set(key, id);
    }
    return id;
  }
}

const SPACE_RUN = /\s+/g;

function lineKey(line: string, o: CompareOptions): string {
  let key = line.normalize('NFC');
  if (o.ignoreWhitespace) key = key.replace(SPACE_RUN, ' ').trim();
  if (o.ignoreCase) key = key.toLowerCase();
  return key;
}

// Words: letters, digits and marks (with ' or ’ inside, "don't"); one CJK character at a time, as those scripts don't
// space words; a run of spaces; a line break; any other character alone.
const WORD_TOKEN = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]|[\p{L}\p{N}\p{M}_]+(?:['’][\p{L}\p{N}\p{M}_]+)*|[^\S\n]+|\n|[\s\S]/gu;
// Characters: one code point at a time, but a run of spaces is one token, so spacing can be ignored.
const CHAR_TOKEN = /[^\S\n]+|\n|[\s\S]/gu;

function tokens(text: string, granularity: 'word' | 'char'): string[] {
  return text.match(granularity === 'word' ? WORD_TOKEN : CHAR_TOKEN) ?? [];
}

const isSpaceRun = (token: string) => token !== '\n' && /^\s+$/.test(token);

function tokenKey(token: string, o: CompareOptions): string {
  if (o.ignoreWhitespace && isSpaceRun(token)) return ' ';
  const key = token.normalize('NFC');
  return o.ignoreCase ? key.toLowerCase() : key;
}

/** A segment of a block's comparison: unchanged (with each side's own text) or only on one side. */
type Segment = { kind: 'same'; a: string; b: string } | { kind: 'removed'; a: string } | { kind: 'added'; b: string };

/**
 * Pushes `segment`, merging it into the last one of its kind. Within a run of changes, removed text and added text
 * are each gathered into one segment ("old words" then "new words", rather than alternating).
 */
function pushSegment(out: Segment[], segment: Segment) {
  if (segment.kind === 'same') {
    const last = out[out.length - 1];
    if (last?.kind === 'same') {
      last.a += segment.a;
      last.b += segment.b;
    } else out.push(segment);
    return;
  }
  // The run of changes since the last unchanged segment: at most one removed and one added, removed first.
  let start = out.length;
  while (start > 0 && out[start - 1].kind !== 'same') start--;
  const run = out.slice(start);
  const removed = run.find((s) => s.kind === 'removed') as { kind: 'removed'; a: string } | undefined;
  const added = run.find((s) => s.kind === 'added') as { kind: 'added'; b: string } | undefined;
  if (segment.kind === 'removed') {
    if (removed) removed.a += segment.a;
    else out.splice(start, 0, segment);
  } else if (added) added.b += segment.b;
  else out.push(segment);
}

/** The changes between two blocks of text, word by word or character by character; `null` when out of time. */
function compareWithin(a: string, b: string, o: CompareOptions, granularity: 'word' | 'char', deadline: number): Segment[] | null {
  const ta = tokens(a, granularity);
  const tb = tokens(b, granularity);
  if (ta.length + tb.length > MAX_DETAIL_TOKENS) return null;
  const remaining = deadline - Date.now();
  if (remaining <= 0) return null;
  const interner = new Interner();
  const ka = ta.map((t) => interner.id(tokenKey(t, o)));
  const kb = tb.map((t) => interner.id(tokenKey(t, o)));
  const changes = diffArrays(ka, kb, { timeout: remaining });
  if (!changes) return null;

  const raw: Segment[] = [];
  let i = 0;
  let j = 0;
  for (const c of changes) {
    if (c.removed) {
      raw.push({ kind: 'removed', a: ta.slice(i, i + c.count).join('') });
      i += c.count;
    } else if (c.added) {
      raw.push({ kind: 'added', b: tb.slice(j, j + c.count).join('') });
      j += c.count;
    } else {
      raw.push({ kind: 'same', a: ta.slice(i, i + c.count).join(''), b: tb.slice(j, j + c.count).join('') });
      i += c.count;
      j += c.count;
    }
  }

  // A space kept between two changed words reads as noise ("~~foo~~bar ~~baz~~qux"): it joins the change instead.
  // Ignored whitespace changed alone isn't a change.
  const out: Segment[] = [];
  raw.forEach((s, k) => {
    const prev = raw[k - 1];
    const next = raw[k + 1];
    if (s.kind === 'same' && prev && next && prev.kind !== 'same' && next.kind !== 'same' && granularity === 'word' && isSpaceRun(s.a) && isSpaceRun(s.b)) {
      pushSegment(out, { kind: 'removed', a: s.a });
      pushSegment(out, { kind: 'added', b: s.b });
    } else if (s.kind === 'removed' && o.ignoreWhitespace && isSpaceRun(s.a)) {
      pushSegment(out, { kind: 'same', a: s.a, b: '' });
    } else if (s.kind === 'added' && o.ignoreWhitespace && isSpaceRun(s.b)) {
      pushSegment(out, { kind: 'same', a: '', b: s.b });
    } else pushSegment(out, s);
  });
  return out;
}

/** Splits parts at line breaks: one list of parts per line. */
function byLine(parts: Part[]): Part[][] {
  const lines: Part[][] = [[]];
  for (const p of parts) {
    const pieces = p.text.split('\n');
    pieces.forEach((piece, k) => {
      if (k > 0) lines.push([]);
      if (piece) lines[lines.length - 1].push({ kind: p.kind, text: piece });
    });
  }
  return lines;
}

function detailOf(segments: Segment[]): NonNullable<ChangeBlock['detail']> {
  const inline: Part[] = [];
  const left: Part[] = [];
  const right: Part[] = [];
  for (const s of segments) {
    if (s.kind === 'same') {
      if (s.b) inline.push({ kind: 'same', text: s.b });
      if (s.a) left.push({ kind: 'same', text: s.a });
      if (s.b) right.push({ kind: 'same', text: s.b });
    } else if (s.kind === 'removed') {
      inline.push({ kind: 'removed', text: s.a });
      left.push({ kind: 'removed', text: s.a });
    } else {
      inline.push({ kind: 'added', text: s.b });
      right.push({ kind: 'added', text: s.b });
    }
  }
  return { inline, left: byLine(left), right: byLine(right) };
}

/** Compares `a` (the original) with `b` (the changed text). */
export function compareTexts(a: string, b: string, options: CompareOptions): DiffResult {
  const deadline = Date.now() + options.timeoutMs;
  const oldLines = splitLines(a);
  const newLines = splitLines(b);
  const interner = new Interner();
  const oldKeys = oldLines.map((l) => interner.id(lineKey(l, options)));
  const oldIds = interner.size;
  const newKeys = newLines.map((l) => interner.id(lineKey(l, options)));
  // Texts without a line in common are one change: no need to search (that search is the slowest there is).
  const disjoint = newKeys.every((id) => id >= oldIds);
  const changes: ArrayChange<number>[] | undefined = disjoint
    ? [
        { value: oldKeys, count: oldKeys.length, added: false, removed: true },
        { value: newKeys, count: newKeys.length, added: true, removed: false },
      ].filter((c) => c.count > 0)
    : diffArrays(oldKeys, newKeys, { timeout: Math.max(1, deadline - Date.now()) });
  if (!changes) return { ok: false, reason: 'timeout' };

  const blocks: Block[] = [];
  let added = 0;
  let removed = 0;
  let coarse = false;
  let i = 0;
  let j = 0;
  for (let k = 0; k < changes.length; k++) {
    const c = changes[k];
    if (!c.added && !c.removed) {
      blocks.push({ kind: 'same', oldStart: i + 1, newStart: j + 1, old: oldLines.slice(i, i + c.count), new: newLines.slice(j, j + c.count) });
      i += c.count;
      j += c.count;
      continue;
    }
    // A run of removals and additions is one block.
    let nRemoved = 0;
    let nAdded = 0;
    for (; k < changes.length && (changes[k].added || changes[k].removed); k++) {
      if (changes[k].added) nAdded += changes[k].count;
      else nRemoved += changes[k].count;
    }
    k--;
    const block: ChangeBlock = { kind: 'change', oldStart: i + 1, newStart: j + 1, removed: oldLines.slice(i, i + nRemoved), added: newLines.slice(j, j + nAdded) };
    if (options.granularity !== 'line' && nRemoved > 0 && nAdded > 0) {
      const segments = compareWithin(block.removed.join('\n'), block.added.join('\n'), options, options.granularity, deadline);
      if (segments) block.detail = detailOf(segments);
      else coarse = true;
    }
    blocks.push(block);
    removed += nRemoved;
    added += nAdded;
    i += nRemoved;
    j += nAdded;
  }
  return { ok: true, blocks, added, removed, identical: a === b, coarse };
}

/**
 * The changes as a unified diff (the format of `diff -u` and `git diff`), with 3 lines of context, or `null` when it
 * takes longer than `timeoutMs`. It is exact, whatever the comparison ignores, so that it applies as a patch.
 */
export function unifiedDiff(a: string, b: string, timeoutMs: number): string | null {
  return createTwoFilesPatch('original', 'changed', a, b, undefined, undefined, { context: 3, timeout: timeoutMs }) ?? null;
}

/** How long a comparison may take in the worker (diff.worker.ts). */
export const WORKER_LIMIT_MS = 5000;
/** How long it may take inline, where it holds up the UI. */
export const INLINE_LIMIT_MS = 1500;

/** What to compare: the two texts, and how. */
export interface DiffInput {
  a: string;
  b: string;
  options: Omit<CompareOptions, 'timeoutMs'>;
}

/** A comparison of `input` allowed `limitMs`, with that limit (the view names it when the comparison gave up). */
export function compareInput(input: DiffInput, limitMs: number): { result: DiffResult; limit: number } {
  return { result: compareTexts(input.a, input.b, { ...input.options, timeoutMs: limitMs }), limit: limitMs };
}
