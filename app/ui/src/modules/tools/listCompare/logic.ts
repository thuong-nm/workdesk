// Comparing two lists of lines: what is in both, only in one, or in either. Each list is read once into a Map from
// the item's comparison key to the item as first written, so 100k lines compare in linear time.

export interface ListOptions {
  /** "Apple" and "apple" are the same item. */
  ignoreCase: boolean;
  /** Spaces and tabs around an item don't count (and aren't shown). */
  trim: boolean;
  /** Lines that are empty, or hold only spaces, are not items. */
  ignoreEmpty: boolean;
}

/** One list: its items in order, the first spelling of each (by comparison key), and how many lines were items. */
export interface ParsedList {
  /** Comparison key → the item as first written. Insertion order is the list's order. */
  items: Map<string, string>;
  /** Items counted with their repeats. */
  total: number;
}

export type ResultKind = 'both' | 'onlyA' | 'onlyB' | 'either';

export type Comparison = Record<ResultKind, string[]> & { a: ParsedList; b: ParsedList };

/** The text's lines (any line break), and nothing for an empty text. */
export const splitLines = (text: string): string[] => (text ? text.split(/\r\n|\n|\r/) : []);

/**
 * The key two items are compared by: the same letters in the same Unicode form (an "é" typed as one character or as
 * "e" + accent is the same), and in lower case when case is ignored.
 */
const keyOf = (item: string, ignoreCase: boolean) => {
  const nfc = item.normalize('NFC');
  return ignoreCase ? nfc.toLowerCase() : nfc;
};

export function parseList(text: string, { ignoreCase, trim, ignoreEmpty }: ListOptions): ParsedList {
  const items = new Map<string, string>();
  let total = 0;
  for (const line of splitLines(text)) {
    const item = trim ? line.trim() : line;
    if (ignoreEmpty && item.trim() === '') continue;
    total++;
    const key = keyOf(item, ignoreCase);
    if (!items.has(key)) items.set(key, item);
  }
  return { items, total };
}

/**
 * The four results, each without repeats, in the lists' order: A's order first, then B's for what only B has. An
 * item found in both is shown as A writes it.
 */
export function compareLists(a: string, b: string, options: ListOptions): Comparison {
  const listA = parseList(a, options);
  const listB = parseList(b, options);
  const both: string[] = [];
  const onlyA: string[] = [];
  const onlyB: string[] = [];
  for (const [key, item] of listA.items) (listB.items.has(key) ? both : onlyA).push(item);
  for (const [key, item] of listB.items) if (!listA.items.has(key)) onlyB.push(item);
  return { a: listA, b: listB, both, onlyA, onlyB, either: [...listA.items.values(), ...onlyB] };
}

/** `items` A→Z for `locale` (undefined: the computer's), numbers by value ("item 2" before "item 10"). */
export function sortItems(items: readonly string[], locale: string | undefined): string[] {
  const collator = new Intl.Collator(locale, { numeric: true });
  return [...items].sort(collator.compare);
}
