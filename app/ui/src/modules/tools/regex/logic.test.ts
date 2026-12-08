import { describe, expect, it } from 'vitest';
import { position } from '../lib/text';
import { FLAGS, groupNames, MAX_MATCHES, normalizeFlags, runRegex, toggleFlag, type RegexInput } from './logic';
import { RegexRunner, type Outcome } from './runner';

const run = (pattern: string, text: string, flags = 'g', replacement = '') => {
  const r = runRegex({ pattern, flags, text, replacement });
  if (!r.ok) throw new Error(r.message);
  return r;
};

describe('matching', () => {
  it('finds every match with g, with its line and column', () => {
    const text = 'Kickoff 2026-01-15,\nreview 2026-03-02.';
    const r = run('\\d{4}-\\d{2}-\\d{2}', text);
    expect(r.global).toBe(true);
    expect(r.truncated).toBe(false);
    expect(r.matches.map((m) => [m.text, m.index, m.end, m.line, m.column])).toEqual([
      ['2026-01-15', 8, 18, 1, 9],
      ['2026-03-02', 27, 37, 2, 8],
    ]);
    for (const m of r.matches) expect({ line: m.line, column: m.column }).toEqual(position(text, m.index));
  });

  it('stops at the first match without g, as JavaScript does', () => {
    const r = run('a', 'banana', '');
    expect(r.global).toBe(false);
    expect(r.matches).toHaveLength(1);
    expect(r.matches[0].index).toBe(1);
    expect(r.replaced).toBe('bnana');
  });

  it('gives numbered and named groups, with where they start', () => {
    const r = run('(?<year>\\d{4})-(\\d{2})(?:-(?<day>\\d{2}))?', 'on 2026-01-15 or 2026-02');
    expect(r.matches[0].groups).toEqual([
      { number: 1, name: 'year', value: '2026', index: 3 },
      { number: 2, name: undefined, value: '01', index: 8 },
      { number: 3, name: 'day', value: '15', index: 11 },
    ]);
    // A group that took no part has no value and no position.
    expect(r.matches[1].groups[2]).toEqual({ number: 3, name: 'day', value: undefined, index: undefined });
  });

  it('honours the flags', () => {
    expect(run('^b', 'a\nb', 'g').matches).toHaveLength(0);
    expect(run('^b', 'a\nb', 'gm').matches[0].line).toBe(2);
    expect(run('a.b', 'a\nb', 'g').matches).toHaveLength(0);
    expect(run('a.b', 'a\nb', 'gs').matches).toHaveLength(1);
    expect(run('X', 'x X', 'gi').matches).toHaveLength(2);
    expect(run('a', 'aab', 'gy').matches).toHaveLength(2);
    expect(run('b', 'ab', 'y').matches).toHaveLength(0);
  });

  it('reports empty matches and steps over them by code point with u', () => {
    expect(run('x*', 'ab').matches.map((m) => [m.index, m.text])).toEqual([
      [0, ''],
      [1, ''],
      [2, ''],
    ]);
    const smile = '\u{1F600}';
    expect(run('(?:)', smile).matches.map((m) => m.index)).toEqual([0, 1, 2]);
    expect(run('(?:)', smile, 'gu').matches.map((m) => m.index)).toEqual([0, 2]);
  });

  it(`stops after ${MAX_MATCHES} matches, but replaces them all`, () => {
    const text = 'a'.repeat(MAX_MATCHES + 5);
    const r = run('a', text, 'g', 'b');
    expect(r.matches).toHaveLength(MAX_MATCHES);
    expect(r.truncated).toBe(true);
    expect(r.replaced).toBe('b'.repeat(MAX_MATCHES + 5));
    expect(run('a', 'a'.repeat(MAX_MATCHES)).truncated).toBe(false);
  });
});

describe('replacing', () => {
  it('reads $1, $<name>, $&, $` and $\' and $$ the JavaScript way', () => {
    const p = '(?<y>\\d{4})-(\\d{2})';
    expect(run(p, 'x 2026-01 y', 'g', '$2/$<y>').replaced).toBe('x 01/2026 y');
    expect(run(p, 'x 2026-01 y', 'g', '[$&]').replaced).toBe('x [2026-01] y');
    expect(run('-', 'a-b', 'g', "$'$`").replaced).toBe('abab');
    expect(run('-', 'a-b', 'g', '$$').replaced).toBe('a$b');
    expect(run('o', 'foo', 'g', '').replaced).toBe('f');
  });
});

describe('what goes wrong', () => {
  it('gives the engine’s message for an invalid expression', () => {
    for (const pattern of ['(', 'a{2,1}', '*', '[b-a]', '(?<n>a)(?<n>b)']) {
      const r = runRegex({ pattern, flags: 'g', text: 'abc', replacement: '' });
      expect(r.ok, pattern).toBe(false);
      if (!r.ok) {
        expect(r.error).toBe('syntax');
        expect(r.message).toMatch(/regular expression/i);
      }
    }
    // Valid without u, not with it.
    expect(runRegex({ pattern: '\\-', flags: 'gu', text: '', replacement: '' }).ok).toBe(false);
  });
});

describe('group names', () => {
  it('counts only the parentheses that capture', () => {
    expect(groupNames('[(](a)(?<n>b)(?:c)(?=d)(?<=e)(?<!f)\\((g)(?i:h)', false)).toEqual([undefined, 'n', undefined]);
    expect(groupNames('[\\]()](x)', false)).toEqual([undefined]);
    expect(groupNames('[[a]--[\\(]](?<v>x)', true)).toEqual(['v']);
  });

  it('matches what the engine numbers', () => {
    const r = run('(a)|(?<b>b)', 'ab');
    expect(r.matches[0].groups.map((g) => g.name)).toEqual([undefined, 'b']);
  });
});

describe('flags', () => {
  it('keeps known flags, once each, in order; v wins over u', () => {
    expect(normalizeFlags('yigg')).toBe('giy');
    expect(normalizeFlags('xq')).toBe('');
    if (FLAGS.includes('v')) expect(normalizeFlags('uv')).toBe('v');
  });

  it('turns u off when v goes on, and the other way round', () => {
    expect(toggleFlag('g', 'i', true)).toBe('gi');
    expect(toggleFlag('gi', 'g', false)).toBe('i');
    if (FLAGS.includes('v')) {
      expect(toggleFlag('gu', 'v', true)).toBe('gv');
      expect(toggleFlag('gv', 'u', true)).toBe('gu');
    }
  });
});

describe('the runner', () => {
  it('runs inline where there is no Worker', () => {
    expect(typeof Worker).toBe('undefined');
    const input: RegexInput = { pattern: 'o', flags: 'g', text: 'foo', replacement: '0' };
    let got: Outcome | null = null;
    new RegexRunner().run(input, (o) => (got = o));
    expect(got).toMatchObject({ kind: 'done', input, result: { ok: true, replaced: 'f00' } });
  });
});
