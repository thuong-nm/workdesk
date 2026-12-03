import type { KeyboardEvent } from 'react';

const KEY_STEP: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };

/**
 * Radio group keys: arrows move and select (wrapping), Home / End jump. Returns the option to select and focus
 * (the key's default action is then prevented), or null for any other key.
 */
export function radioKeyTarget<T>(e: KeyboardEvent, options: readonly T[], current: T): T | null {
  const i = options.indexOf(current);
  let next: number | null = null;
  if (e.key in KEY_STEP) next = (i + KEY_STEP[e.key] + options.length) % options.length;
  else if (e.key === 'Home') next = 0;
  else if (e.key === 'End') next = options.length - 1;
  if (next === null) return null;
  e.preventDefault();
  return options[next];
}
