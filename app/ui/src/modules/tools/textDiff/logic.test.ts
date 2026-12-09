import { describe, expect, it } from 'vitest';
import { compareTexts, splitLines, unifiedDiff, type ChangeBlock, type CompareOptions, type DiffResult, type Part } from './logic';

const LINES: CompareOptions = { granularity: 'line', ignoreWhitespace: false, ignoreCase: false, timeoutMs: 5000 };
const WORDS: CompareOptions = { ...LINES, granularity: 'word' };
const CHARS: CompareOptions = { ...LINES, granularity: 'char' };

function ok(r: DiffResult) {
  if (!r.ok) throw new Error('the comparison gave up');
  return r;
}

const changes = (r: DiffResult) => ok(r).blocks.filter((b): b is ChangeBlock => b.kind === 'change');
/** Parts as a compact string: [-removed-] {+added+}. */
const show = (parts: Part[]) => parts.map((p) => (p.kind === 'same' ? p.text : p.kind === 'removed' ? `[-${p.text}-]` : `{+${p.text}+}`)).join('');

describe('splitting lines', () => {
  it('ends the last line at a final line break, and reads every kind of line break', () => {
    expect(splitLines('')).toEqual([]);
    expect(splitLines('a')).toEqual(['a']);
    expect(splitLines('a\n')).toEqual(['a']);
    expect(splitLines('a\r\nb\rc\n\n')).toEqual(['a', 'b', 'c', '']);
  });
});

describe('comparing by line', () => {
  it('finds added, removed and changed lines, with their numbers', () => {
    const r = ok(compareTexts('one\ntwo\nthree\nfour', 'one\n2\nthree\nfour\nfive', LINES));
    expect(r.blocks).toEqual([
      { kind: 'same', oldStart: 1, newStart: 1, old: ['one'], new: ['one'] },
      { kind: 'change', oldStart: 2, newStart: 2, removed: ['two'], added: ['2'] },
      { kind: 'same', oldStart: 3, newStart: 3, old: ['three', 'four'], new: ['three', 'four'] },
      { kind: 'change', oldStart: 5, newStart: 5, removed: [], added: ['five'] },
    ]);
    expect([r.added, r.removed]).toEqual([2, 1]);
    expect(r.identical).toBe(false);
  });

  it('says when the texts are the same, or the same but for what is ignored', () => {
    const same = ok(compareTexts('a\nb', 'a\nb', LINES));
    expect([same.added, same.removed, same.identical]).toEqual([0, 0, true]);
    const trailing = ok(compareTexts('a\nb', 'a\nb\n', LINES));
    expect([trailing.added, trailing.removed, trailing.identical]).toEqual([0, 0, false]);
    const both = ok(compareTexts('', '', LINES));
    expect(both.blocks).toEqual([]);
  });

  it('compares against an empty text', () => {
    const r = ok(compareTexts('', 'x\ny', LINES));
    expect(r.blocks).toEqual([{ kind: 'change', oldStart: 1, newStart: 1, removed: [], added: ['x', 'y'] }]);
  });

  it('ignores case and whitespace when asked to, each side keeping its own text', () => {
    const a = 'Hello  World\n\tindented';
    const b = 'hello world\nindented   ';
    expect(changes(compareTexts(a, b, LINES))).toHaveLength(1);
    expect(changes(compareTexts(a, b, { ...LINES, ignoreWhitespace: true }))[0].removed).toEqual(['Hello  World']);
    const r = ok(compareTexts(a, b, { ...LINES, ignoreWhitespace: true, ignoreCase: true }));
    expect([r.added, r.removed]).toEqual([0, 0]);
    expect(r.blocks).toEqual([{ kind: 'same', oldStart: 1, newStart: 1, old: ['Hello  World', '\tindented'], new: ['hello world', 'indented   '] }]);
  });

  it('treats the two Unicode forms of an accented letter as the same', () => {
    expect(ok(compareTexts('Hu\u00e9', 'Hue\u0301', LINES)).added).toBe(0);
  });

  it('leaves word detail out at line granularity', () => {
    expect(changes(compareTexts('a b', 'a c', LINES))[0].detail).toBeUndefined();
  });
});

describe('comparing by word', () => {
  it('marks the changed words inside a changed line', () => {
    const [block] = changes(compareTexts('The quick brown fox', 'The quick red fox', WORDS));
    expect(show(block.detail!.inline)).toBe('The quick [-brown-]{+red+} fox');
    expect(block.detail!.left.map(show)).toEqual(['The quick [-brown-] fox']);
    expect(block.detail!.right.map(show)).toEqual(['The quick {+red+} fox']);
  });

  it('gathers neighbouring changed words into one change, the space between them too', () => {
    const [block] = changes(compareTexts('keep foo bar keep', 'keep baz qux keep', WORDS));
    expect(show(block.detail!.inline)).toBe('keep [-foo bar-]{+baz qux+} keep');
  });

  it('splits a block of lines back into its lines on each side', () => {
    const [block] = changes(compareTexts('a\nline one\nline two\nz', 'a\nline 1\nline two!\nnew line\nz', WORDS));
    expect(block.removed).toEqual(['line one', 'line two']);
    expect(block.added).toEqual(['line 1', 'line two!', 'new line']);
    expect(block.detail!.left.map(show)).toEqual(['line [-one-]', 'line two']);
    expect(block.detail!.right.map(show)).toEqual(['line {+1+}', 'line two{+!+}', '{+new line+}']);
  });

  it('shows each side in its own case when case is ignored', () => {
    const [block] = changes(compareTexts('Hello World', 'hello world again', { ...WORDS, ignoreCase: true }));
    expect(block.detail!.left.map(show)).toEqual(['Hello World']);
    expect(block.detail!.right.map(show)).toEqual(['hello world{+ again+}']);
    expect(show(block.detail!.inline)).toBe('hello world{+ again+}');
  });

  it('does not mark spacing when whitespace is ignored', () => {
    const [block] = changes(compareTexts('a  b c', 'a b d', { ...WORDS, ignoreWhitespace: true }));
    expect(block.detail!.left.map(show)).toEqual(['a  b [-c-]']);
    expect(block.detail!.right.map(show)).toEqual(['a b {+d+}']);
  });

  it('compares Chinese character by character, and accented words whole', () => {
    expect(show(changes(compareTexts('我喜欢猫', '我喜欢狗', WORDS))[0].detail!.inline)).toBe('我喜欢[-猫-]{+狗+}');
    expect(show(changes(compareTexts('Thành phố Huế', 'Thành phố Hà Nội', WORDS))[0].detail!.inline)).toBe('Thành phố [-Huế-]{+Hà Nội+}');
  });
});

describe('comparing by character', () => {
  it('marks the changed characters', () => {
    const [block] = changes(compareTexts('colour', 'color', CHARS));
    expect(show(block.detail!.inline)).toBe('colo[-u-]r');
  });

  it('keeps an emoji or other astral character whole', () => {
    const [block] = changes(compareTexts('a\u{1F600}b', 'a\u{1F601}b', CHARS));
    expect(block.detail!.left.map(show)).toEqual(['a[-\u{1F600}-]b']);
  });
});

describe('big inputs', () => {
  it('compares many lines with few changes quickly', () => {
    const lines = Array.from({ length: 50_000 }, (_, k) => `line ${k} of the document`);
    const changed = [...lines];
    changed[100] = 'changed';
    changed.splice(30_000, 1);
    const start = Date.now();
    const r = ok(compareTexts(lines.join('\n'), changed.join('\n'), WORDS));
    expect(Date.now() - start).toBeLessThan(2000);
    expect([r.added, r.removed]).toEqual([1, 2]);
  });

  it('gives up when the texts differ too much for the time allowed', () => {
    const a = Array.from({ length: 20_000 }, (_, k) => `a${k}\ncommon`).join('\n');
    const b = Array.from({ length: 20_000 }, (_, k) => `b${k}\ncommon`).join('\n');
    expect(compareTexts(a, b, { ...LINES, timeoutMs: 20 })).toEqual({ ok: false, reason: 'timeout' });
  });

  it('sees at once that texts without a line in common are one change', () => {
    const a = Array.from({ length: 20_000 }, (_, k) => `a${k}`).join('\n');
    const b = Array.from({ length: 20_000 }, (_, k) => `b${k}`).join('\n');
    const r = ok(compareTexts(a, b, { ...LINES, timeoutMs: 20 }));
    expect([r.removed, r.added, r.blocks.length]).toEqual([20_000, 20_000, 1]);
  });

  it('marks a huge changed block by whole lines rather than word by word', () => {
    const a = Array.from({ length: 3000 }, (_, k) => `old words ${k} here`).join('\n');
    const b = Array.from({ length: 3000 }, (_, k) => `new words ${k} there`).join('\n');
    const r = ok(compareTexts(a, b, WORDS));
    expect(r.coarse).toBe(true);
    expect(changes(r)[0].detail).toBeUndefined();
  });
});

describe('the unified diff', () => {
  it('is a patch with three lines of context', () => {
    const patch = unifiedDiff('1\n2\n3\n4\n5\n6\n7\n8\n', '1\n2\n3\n4\nfive\n6\n7\n8\n', 1000);
    expect(patch).toContain('--- original\n+++ changed\n@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n');
  });

  it('notes a missing line break at the end', () => {
    expect(unifiedDiff('a\n', 'a', 1000)).toContain('-a\n+a\n\\ No newline at end of file');
  });
});
