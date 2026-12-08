import { describe, expect, it } from 'vitest';
import { lorem, MAX_COUNT, WORDS, type Random } from './logic';

/** A seeded generator (mulberry32), so a test sees the same text every run. */
function seeded(seed: number): Random {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const words = (text: string) => text.split(/\s+/).filter(Boolean);
const sentences = (text: string) => text.split(/(?<=\.)\s+/).filter(Boolean);

describe('lorem ipsum', () => {
  it('gives the number of words asked, from the word list', () => {
    for (const count of [1, 3, 8, 9, 10, 57, 400]) {
      for (const classic of [true, false]) {
        const text = lorem({ count, unit: 'words', classic }, seeded(count));
        expect(words(text), `${count} ${classic}`).toHaveLength(count);
        expect(text.endsWith('.')).toBe(true);
      }
    }
    const known = new Set([...WORDS, 'lorem']);
    for (const w of words(lorem({ count: 300, unit: 'words', classic: false }, seeded(1)))) expect(known.has(w.toLowerCase().replace(/[.,]/g, ''))).toBe(true);
  });

  it('starts with the classic sentence when asked', () => {
    expect(lorem({ count: 5, unit: 'words', classic: true })).toBe('Lorem ipsum dolor sit amet.');
    expect(lorem({ count: 2, unit: 'sentences', classic: true }, seeded(2))).toMatch(/^Lorem ipsum dolor sit amet, consectetur adipiscing elit\. [A-Z]/);
    expect(lorem({ count: 1, unit: 'paragraphs', classic: false }, seeded(3)).startsWith('Lorem ipsum dolor sit amet')).toBe(false);
  });

  it('writes sentences with a capital and a full stop, and paragraphs apart', () => {
    const text = lorem({ count: 7, unit: 'sentences', classic: false }, seeded(4));
    const list = sentences(text);
    expect(list).toHaveLength(7);
    for (const s of list) expect(s).toMatch(/^[A-Z][a-z]*(,? [a-z]+)*\.$/);
    const paragraphs = lorem({ count: 4, unit: 'paragraphs', classic: true }, seeded(5)).split('\n\n');
    expect(paragraphs).toHaveLength(4);
    for (const p of paragraphs) expect(sentences(p).length).toBeGreaterThanOrEqual(3);
  });

  it('keeps the count within bounds', () => {
    expect(words(lorem({ count: 0, unit: 'words', classic: false }, seeded(6)))).toHaveLength(1);
    expect(lorem({ count: 10_000, unit: 'paragraphs', classic: false }, seeded(7)).split('\n\n')).toHaveLength(MAX_COUNT.paragraphs);
  });
});
