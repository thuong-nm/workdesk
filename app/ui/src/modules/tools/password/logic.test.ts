import { describe, expect, it } from 'vitest';
import { chosenSets, entropyBits, generatePasswords, LOOK_ALIKES, strength, uniformInts, type PasswordOptions, type RandomFill } from './logic';

const ALL = { lower: true, upper: true, digits: true, symbols: true };
const options = (patch: Partial<PasswordOptions> = {}): PasswordOptions => ({ length: 20, sets: ALL, noLookAlikes: false, ...patch });

/** Hands out `values` in order, then zeros. */
const sequence = (values: number[]): RandomFill => {
  let i = 0;
  return (out) => {
    for (let j = 0; j < out.length; j++) out[j] = values[i++] ?? 0;
  };
};

describe('random numbers', () => {
  it('throws away values that would bias the remainder', () => {
    // 2^32 = 429496729 × 10 + 6: the 6 values from 4294967290 up are refused.
    const int = uniformInts(sequence([4_294_967_295, 4_294_967_290, 4_294_967_289, 13]));
    expect(int(10)).toBe(9);
    expect(int(10)).toBe(3);
  });

  it('covers the whole range evenly', () => {
    const int = uniformInts();
    const counts = [0, 0, 0];
    for (let i = 0; i < 30_000; i++) counts[int(3)]++;
    for (const c of counts) expect(Math.abs(c - 10_000)).toBeLessThan(600);
  });
});

describe('passwords', () => {
  it('have the length asked, from the chosen kinds, with one of each', () => {
    const sets = chosenSets(options());
    for (const p of generatePasswords(options({ length: 4 }), 200)) {
      expect(p).toHaveLength(4);
      for (const set of sets) expect([...p].some((c) => set.includes(c))).toBe(true);
    }
    for (const p of generatePasswords(options({ sets: { ...ALL, upper: false, symbols: false } }), 50)) expect(p).toMatch(/^[a-z0-9]{20}$/);
  });

  it('leave out look-alikes when asked', () => {
    const text = generatePasswords(options({ length: 128, noLookAlikes: true }), 50).join('');
    for (const c of LOOK_ALIKES) expect(text).not.toContain(c);
    expect(chosenSets(options({ noLookAlikes: true }))[2]).toBe('23456789');
  });

  it('are empty when no kind of character is chosen', () => {
    const none = options({ sets: { lower: false, upper: false, digits: false, symbols: false } });
    expect(generatePasswords(none, 2)).toEqual(['', '']);
    expect(entropyBits(none)).toBe(0);
  });

  it('come with their entropy and a word for it', () => {
    expect(entropyBits(options({ sets: { ...ALL, upper: false, digits: false, symbols: false } }))).toBeCloseTo(20 * Math.log2(26));
    expect(entropyBits(options())).toBeCloseTo(20 * Math.log2(90));
    expect(strength(49.9)).toBe('weak');
    expect(strength(50)).toBe('fair');
    expect(strength(70)).toBe('strong');
    expect(strength(100)).toBe('veryStrong');
  });
});
