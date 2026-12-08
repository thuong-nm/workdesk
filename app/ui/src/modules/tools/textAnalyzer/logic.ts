// Counting a text (characters as the eye sees them, words, sentences…) and transforming it (case, accents, lines).
// Intl.Segmenter does the counting where the webview has it; plain regular expressions stand in where it doesn't.
import { lineCount } from '../lib/text';
import { utf8Encode } from '../lib/bytes';

export interface TextStats {
  /** Characters as the eye sees them (grapheme clusters): "é" typed as e + accent is one, a flag is one. */
  characters: number;
  charactersNoSpaces: number;
  words: number;
  /** As the input box counts them: line breaks + 1 (an empty text has none). */
  lines: number;
  sentences: number;
  /** Runs of lines that are not blank, separated by blank lines. */
  paragraphs: number;
  /** Its size in UTF-8. */
  bytes: number;
}

const hasSegmenter = typeof Intl !== 'undefined' && 'Segmenter' in Intl;
const SPACE = /\s/u;
const LETTER_OR_DIGIT = /[\p{L}\p{N}]/u;
/** What can join its neighbours into one character: combining marks, joiners, Hangul jamo, and anything past U+FFFF
 *  (emoji, flags) or a lone surrogate. */
const CLUSTERING = /\u200c|\u200d|[\p{M}\u1100-\u11ff\ua960-\ua97f\ud7b0-\ud7ff\ud800-\udfff\u{10000}-\u{10ffff}]/u;

/** Whether the UTF-16 code unit `c` is one of the spaces `\s` matches. */
const isSpace = (c: number) =>
  c === 32 ||
  (c >= 9 && c <= 13) ||
  c === 0xa0 ||
  c === 0x1680 ||
  (c >= 0x2000 && c <= 0x200a) ||
  c === 0x2028 ||
  c === 0x2029 ||
  c === 0x202f ||
  c === 0x205f ||
  c === 0x3000 ||
  c === 0xfeff;

function countCharacters(text: string): { characters: number; noSpaces: number } {
  // Most text (code, data, Vietnamese typed with precomposed letters) has nothing that joins characters: then each
  // code unit is one, except a CR LF pair, which is one line break. Counting them is much faster than segmenting.
  if (!CLUSTERING.test(text)) {
    let spaces = 0;
    let crlf = 0;
    for (let i = 0; i < text.length; i++) {
      const c = text.charCodeAt(i);
      if (!isSpace(c)) continue;
      spaces++;
      if (c === 13 && text.charCodeAt(i + 1) === 10) crlf++;
    }
    return { characters: text.length - crlf, noSpaces: text.length - spaces };
  }
  let characters = 0;
  let noSpaces = 0;
  if (hasSegmenter) {
    for (const { segment } of new Intl.Segmenter(undefined, { granularity: 'grapheme' }).segment(text)) {
      characters++;
      if (!SPACE.test(segment)) noSpaces++;
    }
  } else {
    // Code points, with combining marks counted with their letter.
    for (const c of text) {
      if (/\p{M}/u.test(c) && characters > 0) continue;
      characters++;
      if (!SPACE.test(c)) noSpaces++;
    }
  }
  return { characters, noSpaces };
}

function countWords(text: string, locale: string | undefined): number {
  if (!hasSegmenter) return text.match(/[\p{L}\p{M}\p{N}]+(?:['’.-][\p{L}\p{M}\p{N}]+)*/gu)?.length ?? 0;
  let n = 0;
  for (const s of new Intl.Segmenter(locale, { granularity: 'word' }).segment(text)) if (s.isWordLike) n++;
  return n;
}

function countSentences(text: string, locale: string | undefined): number {
  let n = 0;
  if (hasSegmenter) {
    for (const { segment } of new Intl.Segmenter(locale, { granularity: 'sentence' }).segment(text)) if (LETTER_OR_DIGIT.test(segment)) n++;
    return n;
  }
  // A sentence ends at . ! ? (and their CJK forms) followed by a space, or at a line break.
  for (const part of text.split(/(?<=[.!?…。！？])\s+|\n/u)) if (LETTER_OR_DIGIT.test(part)) n++;
  return n;
}

function countParagraphs(text: string): number {
  let n = 0;
  let inParagraph = false;
  for (const line of text.split('\n')) {
    const blank = line.trim() === '';
    if (!blank && !inParagraph) n++;
    inParagraph = !blank;
  }
  return n;
}

/** Everything the stats block shows. `locale` guides where words and sentences end (undefined: the computer's). */
export function textStats(text: string, locale?: string): TextStats {
  const { characters, noSpaces } = countCharacters(text);
  return {
    characters,
    charactersNoSpaces: noSpaces,
    words: countWords(text, locale),
    lines: lineCount(text),
    sentences: countSentences(text, locale),
    paragraphs: countParagraphs(text),
    bytes: utf8Encode(text).length,
  };
}

// --- Transformations ---

export const TRANSFORMS = [
  'upper',
  'lower',
  'title',
  'sentence',
  'camel',
  'pascal',
  'snake',
  'constant',
  'kebab',
  'removeAccents',
  'slug',
  'sortAz',
  'sortZa',
  'reverse',
  'dedupe',
  'removeEmpty',
  'trimLines',
] as const;
export type Transform = (typeof TRANSFORMS)[number];

/**
 * Applies `fn` to the lines of `text` (any line break; the result uses \n). A line break at the very end is kept
 * there, rather than becoming an empty line that sorting would move to the top.
 */
function onLines(text: string, fn: (lines: string[]) => string[]): string {
  if (!text) return text;
  const lines = text.split(/\r\n|\n|\r/);
  const endsWithBreak = lines.length > 1 && lines[lines.length - 1] === '';
  if (endsWithBreak) lines.pop();
  const out = fn(lines).join('\n');
  return endsWithBreak ? `${out}\n` : out;
}

/** Latin letters with a stroke, which have no decomposed form to strip. */
const STROKES: Record<string, string> = { đ: 'd', Đ: 'D', ł: 'l', Ł: 'L', ø: 'o', Ø: 'O', ħ: 'h', Ħ: 'H' };

/**
 * The text without accents: "Tiếng Việt, đường" → "Tieng Viet, duong", "Crème brûlée" → "Creme brulee". Only the
 * accents of Latin, Greek and Cyrillic letters go; marks other scripts need to be read (Thai, Hindi…) stay.
 */
export const removeAccents = (text: string): string =>
  text
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[đĐłŁøØħĦ]/g, (c) => STROKES[c])
    .normalize('NFC');

const capitalize = (word: string) => word.charAt(0).toUpperCase() + word.slice(1).toLowerCase();

const UPPER = '[\\p{Lu}\\p{Lt}]';
const LOWER = '[\\p{Ll}\\p{M}]';
const WORD = new RegExp(
  [
    `${UPPER}+\\p{N}*(?=${UPPER}${LOWER})`, // an acronym before a word: "XML" in "XMLHttp", "HTML5" in "HTML5Parser"
    `${UPPER}?${LOWER}+\\p{N}*`, // "Http", "user", "md5"
    `${UPPER}+\\p{N}*`, // "ID", "API2"
    `\\p{N}+${LOWER}*`, // "2", "2nd"
    '[\\p{Lo}\\p{Lm}\\p{M}]+', // letters without case (Chinese…)
  ].join('|'),
  'gu',
);

/**
 * The words of an identifier or a phrase: "XMLHttpRequest" → XML Http Request, "user_id" → user id, "md5Hash" → md5
 * Hash, "Tên khách hàng" → Tên khách hàng. Apostrophes join ("don't" → dont); every other symbol separates.
 */
export const splitWords = (text: string): string[] => text.normalize('NFC').replace(/['’]/g, '').match(WORD) ?? [];

type Joiner = (words: string[]) => string;
const IDENTIFIERS: Record<'camel' | 'pascal' | 'snake' | 'constant' | 'kebab', Joiner> = {
  camel: (w) => w.map((x, i) => (i === 0 ? x.toLowerCase() : capitalize(x))).join(''),
  pascal: (w) => w.map(capitalize).join(''),
  snake: (w) => w.map((x) => x.toLowerCase()).join('_'),
  constant: (w) => w.map((x) => x.toUpperCase()).join('_'),
  kebab: (w) => w.map((x) => x.toLowerCase()).join('-'),
};

/** Each word with a capital first letter, the rest in lower case ("don't" stays one word). */
const titleCase = (text: string) =>
  text.toLowerCase().replace(/(^|[^\p{L}\p{M}\p{N}'’])(\p{L})/gu, (_, before: string, letter: string) => before + letter.toUpperCase());

/** Lower case, with a capital at the start of the text, of each line and after . ! ? (and their CJK forms). */
const sentenceCase = (text: string) =>
  text.toLowerCase().replace(/(^|\n|[.!?…。！？]["'”’)\]]*\s+)([^\p{L}\n]*)(\p{L})/gu, (_, end: string, lead: string, letter: string) => end + lead + letter.toUpperCase());

const slugify = (line: string) =>
  removeAccents(line)
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{N}]+/gu, '-')
    .replace(/^-+|-+$/g, '');

/** `text` transformed. Identifier cases and slugs work line by line, so a list of names converts in one go. */
export function transformText(text: string, kind: Transform, locale?: string): string {
  switch (kind) {
    case 'upper':
      return text.toUpperCase();
    case 'lower':
      return text.toLowerCase();
    case 'title':
      return titleCase(text);
    case 'sentence':
      return sentenceCase(text);
    case 'camel':
    case 'pascal':
    case 'snake':
    case 'constant':
    case 'kebab':
      return onLines(text, (lines) => lines.map((line) => IDENTIFIERS[kind](splitWords(line))));
    case 'removeAccents':
      return removeAccents(text);
    case 'slug':
      return onLines(text, (lines) => lines.map(slugify));
    case 'sortAz':
    case 'sortZa': {
      const collator = new Intl.Collator(locale, { numeric: true });
      const sign = kind === 'sortAz' ? 1 : -1;
      return onLines(text, (lines) => lines.sort((a, b) => sign * collator.compare(a, b)));
    }
    case 'reverse':
      return onLines(text, (lines) => lines.reverse());
    case 'dedupe':
      return onLines(text, (lines) => [...new Set(lines)]);
    case 'removeEmpty':
      return onLines(text, (lines) => lines.filter((line) => line.trim() !== ''));
    case 'trimLines':
      return onLines(text, (lines) => lines.map((line) => line.trim()));
  }
}
