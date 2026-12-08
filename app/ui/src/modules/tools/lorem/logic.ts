// Lorem ipsum: pseudo-Latin placeholder text from the classic word list (Cicero, De finibus, as typesetters have
// mangled it since the 1500s), by words, sentences or paragraphs. Pure functions; the randomness is passed in.

export const WORDS = [
  'a', 'ab', 'accusamus', 'accusantium', 'ad', 'adipisci', 'adipiscing', 'aliqua', 'aliquam', 'aliquid', 'aliquip',
  'amet', 'anim', 'animi', 'aperiam', 'architecto', 'asperiores', 'aspernatur', 'assumenda', 'atque', 'aut', 'aute',
  'autem', 'beatae', 'blanditiis', 'cillum', 'commodi', 'commodo', 'consectetur', 'consequat', 'consequatur',
  'consequuntur', 'corporis', 'corrupti', 'culpa', 'cum', 'cumque', 'cupidatat', 'cupiditate', 'debitis', 'delectus',
  'deleniti', 'deserunt', 'dicta', 'dignissimos', 'distinctio', 'do', 'dolor', 'dolore', 'dolorem', 'doloremque',
  'dolores', 'doloribus', 'dolorum', 'duis', 'ducimus', 'ea', 'eaque', 'earum', 'eius', 'eiusmod', 'eligendi', 'elit',
  'enim', 'eos', 'error', 'esse', 'est', 'et', 'eum', 'eveniet', 'ex', 'excepteur', 'excepturi', 'exercitation',
  'exercitationem', 'expedita', 'explicabo', 'facere', 'facilis', 'fugiat', 'fugit', 'harum', 'hic', 'id', 'illo',
  'illum', 'impedit', 'in', 'incididunt', 'inventore', 'ipsa', 'ipsam', 'ipsum', 'irure', 'iste', 'itaque', 'iure',
  'iusto', 'labore', 'laboriosam', 'laborum', 'laudantium', 'libero', 'magna', 'magnam', 'magni', 'maiores', 'maxime',
  'minim', 'minima', 'minus', 'modi', 'molestiae', 'molestias', 'mollit', 'mollitia', 'nam', 'natus', 'necessitatibus',
  'nemo', 'neque', 'nesciunt', 'nihil', 'nisi', 'nobis', 'non', 'nostrud', 'nostrum', 'nulla', 'numquam', 'obcaecati',
  'occaecat', 'odio', 'odit', 'officia', 'officiis', 'omnis', 'optio', 'pariatur', 'perferendis', 'perspiciatis',
  'placeat', 'porro', 'possimus', 'praesentium', 'proident', 'provident', 'quae', 'quaerat', 'quam', 'quas', 'quasi',
  'qui', 'quia', 'quibusdam', 'quidem', 'quis', 'quisquam', 'quo', 'quod', 'quos', 'ratione', 'recusandae',
  'reiciendis', 'rem', 'repellat', 'repellendus', 'reprehenderit', 'repudiandae', 'rerum', 'saepe', 'sapiente', 'sed',
  'sequi', 'similique', 'sint', 'sit', 'soluta', 'sunt', 'suscipit', 'tempor', 'tempora', 'tempore', 'temporibus',
  'tenetur', 'totam', 'ullam', 'ullamco', 'unde', 'ut', 'velit', 'veniam', 'veritatis', 'vero', 'vitae', 'voluptas',
  'voluptate', 'voluptatem', 'voluptates', 'voluptatibus', 'voluptatum',
];

/** The classic opening sentence. */
const OPENING = ['lorem', 'ipsum', 'dolor', 'sit', 'amet,', 'consectetur', 'adipiscing', 'elit'];

export type LoremUnit = 'words' | 'sentences' | 'paragraphs';

/** The most of each unit one go makes. */
export const MAX_COUNT: Record<LoremUnit, number> = { words: 5000, sentences: 500, paragraphs: 100 };

export interface LoremOptions {
  count: number;
  unit: LoremUnit;
  /** Start with "Lorem ipsum dolor sit amet, consectetur adipiscing elit." */
  classic: boolean;
}

/** A random number in [0, 1), like Math.random. */
export type Random = () => number;

const between = (random: Random, min: number, max: number) => min + Math.floor(random() * (max - min + 1));
const capitalise = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** `n` random words, never the same word twice in a row. */
function randomWords(n: number, random: Random): string[] {
  const out: string[] = [];
  while (out.length < n) {
    const w = WORDS[Math.floor(random() * WORDS.length)];
    if (w !== out[out.length - 1]) out.push(w);
  }
  return out;
}

/** Words into a sentence: a capital, a comma or two in a long one, a full stop. */
function sentence(words: string[], random: Random): string {
  const w = [...words];
  if (w.length >= 8) {
    const commas = w.length >= 14 ? 2 : 1;
    for (let c = 0; c < commas; c++) {
      const at = between(random, 2, w.length - 3);
      if (!w[at].endsWith(',')) w[at] += ',';
    }
  }
  const text = w.join(' ');
  return `${capitalise(text.replace(/,$/, ''))}.`;
}

/** Sentence lengths that add up to `total` words: 4 to 16 each, the last never shorter than 3 when it can be helped. */
function sentenceLengths(total: number, random: Random): number[] {
  const lengths: number[] = [];
  let left = total;
  while (left > 0) {
    let n = Math.min(left, between(random, 4, 16));
    if (left - n > 0 && left - n < 3) n = left;
    lengths.push(n);
    left -= n;
  }
  return lengths;
}

/** Makes the placeholder text: words and sentences as one paragraph, paragraphs separated by a blank line. */
export function lorem({ count, unit, classic }: LoremOptions, random: Random = Math.random): string {
  const n = Math.min(MAX_COUNT[unit], Math.max(1, Math.round(count)));
  let first = classic;
  /** A sentence of `length` words (or the opening, when it is still to come). */
  const nextSentence = (length: number) => {
    if (first) {
      first = false;
      return `${capitalise(OPENING.slice(0, length).join(' ').replace(/,$/, ''))}.`;
    }
    return sentence(randomWords(length, random), random);
  };

  if (unit === 'words') {
    const lengths = classic && n <= OPENING.length ? [n] : sentenceLengths(n - (classic ? OPENING.length : 0), random);
    if (classic && n > OPENING.length) lengths.unshift(OPENING.length);
    return lengths.map(nextSentence).join(' ');
  }
  const sentences = (k: number) => Array.from({ length: k }, () => nextSentence(first ? OPENING.length : between(random, 6, 14))).join(' ');
  if (unit === 'sentences') return sentences(n);
  return Array.from({ length: n }, () => sentences(between(random, 3, 7))).join('\n\n');
}
