// Dates in the UI. A task's start / due dates are calendar days ("YYYY-MM-DD", no time, no zone): they are read and
// shown in local time, never through `new Date("YYYY-MM-DD")` (that parses as UTC midnight and can show the day
// before). Task updates carry a moment (ms epoch UTC), edited with a `datetime-local` field in local time.
// Formatting follows the UI language (`dateLocale`: the computer's locale when the UI is in English).
import { dateLocale } from '@/lib/i18n';

const DAY = /^(\d{4})-(\d{2})-(\d{2})$/;

/** "YYYY-MM-DD" → that day at local midnight; null when it is not a real day. */
export function parseDay(iso: string): Date | null {
  const m = DAY.exec(iso.trim());
  if (!m) return null;
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const date = new Date(y, mo - 1, d);
  // `new Date` maps years 0–99 to 1900–1999.
  date.setFullYear(y);
  return date.getFullYear() === y && date.getMonth() === mo - 1 && date.getDate() === d ? date : null;
}

/** "YYYY-MM-DD" of the local day of `d`. */
export function localDay(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${String(d.getFullYear()).padStart(4, '0')}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The formatters for the language in use, made again only when it changes. */
let formats: { locale: string | undefined; dayShort: Intl.DateTimeFormat; dayLong: Intl.DateTimeFormat; moment: Intl.DateTimeFormat } | null =
  null;

function formatters() {
  const locale = dateLocale();
  if (!formats || formats.locale !== locale) {
    formats = {
      locale,
      dayShort: new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short' }),
      dayLong: new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short', year: 'numeric' }),
      moment: new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' }),
    };
  }
  return formats;
}

/** Short day for a card: "12 Dec" in the current year, "12 Dec 2027" otherwise (localised). */
export function formatDay(iso: string, now: Date = new Date()): string {
  const date = parseDay(iso);
  if (!date) return iso;
  const { dayShort, dayLong } = formatters();
  return (date.getFullYear() === now.getFullYear() ? dayShort : dayLong).format(date);
}

/** The day with its year: "12 Dec 2026" (tooltips, accessible names). */
export function formatDayLong(iso: string): string {
  const date = parseDay(iso);
  return date ? formatters().dayLong.format(date) : iso;
}

/** A moment, to the minute: "12 Dec 2026, 14:30" (localised). */
export function formatMoment(ms: number): string {
  return formatters().moment.format(new Date(ms));
}

const pad = (n: number, width = 2) => String(n).padStart(width, '0');

/** ms epoch → the value of a `datetime-local` field ("YYYY-MM-DDTHH:mm", local time). */
export function toLocalInput(ms: number): string {
  const d = new Date(ms);
  return `${pad(d.getFullYear(), 4)}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

const LOCAL = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?/;

/** A `datetime-local` value (local time) → ms epoch; null when empty or malformed. */
export function fromLocalInput(value: string): number | null {
  const m = LOCAL.exec(value.trim());
  if (!m) return null;
  const [y, mo, d, h, mi, s] = m.slice(1).map((x) => Number(x ?? 0));
  const date = new Date(y, mo - 1, d, h, mi, s);
  date.setFullYear(y);
  return Number.isNaN(date.getTime()) ? null : date.getTime();
}
