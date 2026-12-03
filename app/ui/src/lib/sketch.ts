import type { Color } from './api';

/** Small, stable string hash (FNV-1a). */
export function hashString(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}

const SKETCH = ['rounded-sketch-1', 'rounded-sketch-2', 'rounded-sketch-3', 'rounded-sketch-4'] as const;

/** One of the four hand-drawn border shapes, stable for a given id (DESIGN.md → Shapes). */
export function sketchRadius(id: string): (typeof SKETCH)[number] {
  return SKETCH[hashString(id) % SKETCH.length];
}

/** Highlighter swash behind text for a palette role. */
export const ROLE_MARK: Record<Color, string> = {
  pencil: 'bg-highlight-pencil',
  blue: 'bg-highlight-blue',
  yellow: 'bg-highlight-yellow',
  green: 'bg-highlight-green',
  pink: 'bg-highlight-pink',
  orange: 'bg-highlight-orange',
  red: 'bg-highlight-red',
};

/** Task card background for its column's palette role (DESIGN.md → Palette roles): a light wash of the role's
 *  highlighter; "pencil" (Pending, uncoloured) keeps plain paper. */
export const ROLE_CARD: Record<Color, string> = {
  pencil: 'bg-surface',
  blue: 'bg-tint-blue',
  yellow: 'bg-tint-yellow',
  green: 'bg-tint-green',
  pink: 'bg-tint-pink',
  orange: 'bg-tint-orange',
  red: 'bg-tint-red',
};

/** Status dot fill for a palette role. */
export const ROLE_DOT: Record<Color, string> = {
  pencil: 'bg-ink-faint',
  blue: 'bg-highlight-blue',
  yellow: 'bg-highlight-yellow',
  green: 'bg-highlight-green',
  pink: 'bg-highlight-pink',
  orange: 'bg-highlight-orange',
  red: 'bg-status-red',
};

/** Initials for an avatar: first letter of the first and last word ("Đặng Thuỳ Trâm" → "ĐT"). */
export function initials(name: string): string {
  const words = name.normalize('NFC').trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return '?';
  const first = (w: string) => Array.from(w)[0] ?? '';
  const out = words.length === 1 ? first(words[0]) : first(words[0]) + first(words[words.length - 1]);
  return out.toLocaleUpperCase('vi');
}

/** http(s) URL? (task Source is shown as a link then). */
export function asUrl(value: string): URL | null {
  const v = value.trim();
  if (!/^https?:\/\//i.test(v)) return null;
  try {
    return new URL(v);
  } catch {
    return null;
  }
}

/** True when keyboard focus is in a text field (single-key shortcuts must not fire). */
export function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName;
  if (tag === 'TEXTAREA' || tag === 'SELECT') return true;
  if (tag === 'INPUT') {
    const type = (target as HTMLInputElement).type;
    return !['checkbox', 'radio', 'button', 'submit', 'reset', 'range', 'color'].includes(type);
  }
  return false;
}
