/** A Tailwind `size-*` class, with the variants before it (`wide:size-6` → `wide:`). */
const SIZE = /^((?:[\w-]+:)*)size-/;

/**
 * Joins class names, skipping falsy values. A `size-*` class replaces an earlier one with the same variants, so a
 * component's default size (`Icon`'s `size-5`, `Avatar`'s `size-avatar`) gives way to the caller's: with both, CSS
 * would apply whichever Tailwind writes last, and it writes them by name (`size-12`, `size-4`, `size-5`, …), not in
 * the order given here.
 */
export function cn(...parts: (string | false | null | undefined)[]): string {
  const joined = parts.filter(Boolean).join(' ');
  const first = joined.indexOf('size-');
  if (first < 0 || joined.indexOf('size-', first + 1) < 0) return joined;
  const classes = joined.split(/\s+/).filter(Boolean);
  const lastSize = new Map<string, number>();
  classes.forEach((c, i) => {
    const m = SIZE.exec(c);
    if (m) lastSize.set(m[1], i);
  });
  return classes
    .filter((c, i) => {
      const m = SIZE.exec(c);
      return !m || lastSize.get(m[1]) === i;
    })
    .join(' ');
}
