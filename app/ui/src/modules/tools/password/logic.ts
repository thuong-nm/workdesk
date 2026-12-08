// Random passwords from the system's cryptographic generator. Each character is drawn with rejection sampling (no
// modulo bias), and a password missing one of the chosen kinds of character is drawn again, so every password that
// has them all is equally likely. Pure functions; randomness is passed in, so tests can fix it.

export type CharSet = 'lower' | 'upper' | 'digits' | 'symbols';
export const SETS: readonly CharSet[] = ['lower', 'upper', 'digits', 'symbols'];

const CHARS: Record<CharSet, string> = {
  lower: 'abcdefghijklmnopqrstuvwxyz',
  upper: 'ABCDEFGHIJKLMNOPQRSTUVWXYZ',
  digits: '0123456789',
  // ASCII punctuation without quotes, backslash and backtick, which break out of strings in code, shells and JSON.
  symbols: '!#$%&()*+,-./:;<=>?@[]^_{|}~',
};

/** Characters people mistake for one another. */
export const LOOK_ALIKES = 'Il1O0o';

export const MIN_LENGTH = 4;
export const MAX_LENGTH = 128;

export interface PasswordOptions {
  length: number;
  sets: Record<CharSet, boolean>;
  noLookAlikes: boolean;
}

/** The characters of each chosen kind (look-alikes left out when asked). */
export function chosenSets({ sets, noLookAlikes }: Pick<PasswordOptions, 'sets' | 'noLookAlikes'>): string[] {
  return SETS.filter((s) => sets[s]).map((s) => (noLookAlikes ? [...CHARS[s]].filter((c) => !LOOK_ALIKES.includes(c)).join('') : CHARS[s]));
}

/** Fills `values` with random 32-bit numbers (crypto.getRandomValues in the app). */
export type RandomFill = (values: Uint32Array<ArrayBuffer>) => void;

export const cryptoFill: RandomFill = (values) => {
  crypto.getRandomValues(values);
};

/**
 * A source of uniform whole numbers in `[0, n)`: 32-bit random values at or above the largest multiple of `n` are
 * thrown away, so every remainder is equally likely. Random values are fetched 256 at a time.
 */
export function uniformInts(fill: RandomFill = cryptoFill): (n: number) => number {
  const buffer = new Uint32Array(256);
  let next = buffer.length;
  const draw = () => {
    if (next === buffer.length) {
      fill(buffer);
      next = 0;
    }
    return buffer[next++];
  };
  return (n) => {
    const limit = 2 ** 32 - (2 ** 32 % n);
    for (;;) {
      const x = draw();
      if (x < limit) return x % n;
    }
  };
}

/** One password: `length` characters from all the chosen kinds, with at least one of each. */
export function generatePassword(options: PasswordOptions, int: (n: number) => number): string {
  const sets = chosenSets(options);
  if (sets.length === 0) return '';
  const alphabet = sets.join('');
  const length = Math.min(MAX_LENGTH, Math.max(MIN_LENGTH, Math.round(options.length)));
  for (;;) {
    let password = '';
    for (let i = 0; i < length; i++) password += alphabet[int(alphabet.length)];
    if (sets.every((set) => [...set].some((c) => password.includes(c)))) return password;
  }
}

export function generatePasswords(options: PasswordOptions, count: number, fill: RandomFill = cryptoFill): string[] {
  const int = uniformInts(fill);
  return Array.from({ length: count }, () => generatePassword(options, int));
}

/** Bits of entropy of a password drawn from these options: length × log2(alphabet size). */
export function entropyBits(options: PasswordOptions): number {
  const size = chosenSets(options).join('').length;
  return size === 0 ? 0 : Math.min(MAX_LENGTH, Math.max(MIN_LENGTH, Math.round(options.length))) * Math.log2(size);
}

export type Strength = 'weak' | 'fair' | 'strong' | 'veryStrong';

export const strength = (bits: number): Strength => (bits < 50 ? 'weak' : bits < 70 ? 'fair' : bits < 100 ? 'strong' : 'veryStrong');
