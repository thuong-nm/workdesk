// Plain-text helpers for notes: list snippets, edited times, export file names, list order.
import type { Note } from '@/lib/api';
import { dateLocale } from '@/lib/i18n';
import { S } from '@/lib/strings';

/** The title shown for a note ("Untitled" when blank). */
export const displayTitle = (title: string) => title.trim() || S.notes.untitled;

/** Markdown → one line of plain text: no markup, no link targets, no code fences. */
export function stripMarkdown(md: string): string {
  return md
    .replace(/<[^>]*>/g, ' ') // raw HTML
    .replace(/^ {0,3}(```|~~~).*$/gm, ' ') // code fences (the code itself stays)
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1') // images → alt
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1') // links → text
    .replace(/\[([^\]]*)\]\[[^\]]*\]/g, '$1') // reference links
    .replace(/^ {0,3}\[[^\]]+\]:\s*\S+.*$/gm, ' ') // link definitions
    .replace(/^ {0,3}#{1,6}\s+/gm, '') // headings
    .replace(/^ {0,3}>\s?/gm, '') // quotes
    .replace(/^\s*(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?/gm, '') // list markers and task boxes
    .replace(/^ {0,3}(?:[-*_]\s*){3,}$/gm, ' ') // rules
    .replace(/^\s*\|?(?:\s*:?-{3,}:?\s*\|)+\s*:?-*:?\s*\|?\s*$/gm, ' ') // table separator rows
    .replace(/\|/g, ' ')
    .replace(/(\*\*|__|~~|`+)/g, '') // emphasis, code spans
    .replace(/(^|[\s(])[*_]([^\s*_][^*_]*?)[*_](?=[\s).,;:!?]|$)/g, '$1$2') // single * or _ emphasis
    .replace(/\s+/g, ' ')
    .trim();
}

/** First words of the body for the list. A first line that just repeats the title is skipped. */
export function noteSnippet(body: string, title: string, max = 160): string {
  const lines = body.split('\n');
  const first = lines.findIndex((l) => l.trim());
  if (first >= 0 && stripMarkdown(lines[first]).toLocaleLowerCase() === title.trim().toLocaleLowerCase()) lines.splice(first, 1);
  const text = stripMarkdown(lines.join('\n'));
  return text.length > max ? `${text.slice(0, max - 1).trimEnd()}…` : text;
}

const sameDay = (a: Date, b: Date) => a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();

/** "just now", "5 min ago", "3 h ago" (today), "Yesterday", "3 Dec", "3 Dec 2025". */
export function noteTime(ms: number, now: number): string {
  const seconds = Math.max(0, (now - ms) / 1000);
  if (seconds < 45) return S.notes.time.justNow;
  const minutes = Math.max(1, Math.round(seconds / 60));
  if (minutes < 60) return S.notes.time.minutesAgo(minutes);
  const then = new Date(ms);
  const today = new Date(now);
  if (sameDay(then, today)) return S.notes.time.hoursAgo(Math.max(1, Math.round(minutes / 60)));
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  if (sameDay(then, yesterday)) return S.notes.time.yesterday;
  // English keeps its "3 Dec"; a translation uses its own order ("3 thg 12", "12月3日").
  return then.toLocaleDateString(dateLocale() ?? 'en-GB', {
    day: 'numeric',
    month: 'short',
    ...(then.getFullYear() !== today.getFullYear() && { year: 'numeric' }),
  });
}

const WINDOWS_RESERVED = /^(con|prn|aux|nul|com\d|lpt\d)$/i;

/** A file name (without extension) that every OS accepts, from a note title. */
export function safeFileName(title: string): string {
  const name = title
    .normalize('NFC')
    .replace(/[<>:"/\\|?*]/g, '-')
    .replace(/\s+/g, ' ')
    .split('')
    .filter((c) => c.charCodeAt(0) >= 32 && c.charCodeAt(0) !== 127)
    .join('')
    .replace(/^[\s.]+|[\s.]+$/g, '')
    .slice(0, 120)
    .trim();
  if (!name) return S.notes.untitled;
  return WINDOWS_RESERVED.test(name) ? `${name}_` : name;
}

/** The list order of `notes_list`: pinned first, then most recently updated. */
export function sortNotes(notes: Note[]): Note[] {
  return [...notes].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt);
}
