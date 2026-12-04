// The time a report covers: a local day, a week (Monday to Sunday), a month, or the days picked. Days are
// "YYYY-MM-DD" in local time (lib/dates.ts); the range sent to Rust is [start of the first day, start of the day after
// the last) in ms epoch, so a day with a clock change is still one whole day.
import { localDay, parseDay } from '@/lib/dates';
import { dateLocale } from '@/lib/i18n';

export type Period = 'day' | 'week' | 'month' | 'custom';
export const PERIODS: readonly Period[] = ['day', 'week', 'month', 'custom'];

/** The longest range a report covers, in days (core's `MAX_SPAN_DAYS`). */
export const MAX_DAYS = 366;

export interface DayRange {
  /** First day, "YYYY-MM-DD". */
  fromDay: string;
  /** Last day, included. */
  toDay: string;
}

export interface Range extends DayRange {
  /** ms epoch: the start of `fromDay`. */
  from: number;
  /** ms epoch: the start of the day after `toDay` (excluded). */
  to: number;
}

const addDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
const dayOf = (iso: string) => parseDay(iso) ?? new Date();

/** How many days `range` covers (both ends included). */
export function dayCount({ fromDay, toDay }: DayRange): number {
  const a = dayOf(fromDay);
  const b = dayOf(toDay);
  // Calendar days, whatever clock change lies between them.
  return Math.round((Date.UTC(b.getFullYear(), b.getMonth(), b.getDate()) - Date.UTC(a.getFullYear(), a.getMonth(), a.getDate())) / 86_400_000) + 1;
}

/** The days of the period that holds `anchor` (custom: the days given, in order). */
export function periodDays(period: Period, anchor: string, custom: DayRange): DayRange {
  const d = dayOf(anchor);
  switch (period) {
    case 'day':
      return { fromDay: localDay(d), toDay: localDay(d) };
    case 'week': {
      // Monday first (ISO weeks): getDay() is 0 on Sunday.
      const monday = addDays(d, -((d.getDay() + 6) % 7));
      return { fromDay: localDay(monday), toDay: localDay(addDays(monday, 6)) };
    }
    case 'month':
      return { fromDay: localDay(new Date(d.getFullYear(), d.getMonth(), 1)), toDay: localDay(new Date(d.getFullYear(), d.getMonth() + 1, 0)) };
    case 'custom':
      return custom.fromDay <= custom.toDay ? { ...custom } : { fromDay: custom.toDay, toDay: custom.fromDay };
  }
}

/** The instants of a range of days. */
export function toRange(days: DayRange): Range {
  return { ...days, from: dayOf(days.fromDay).getTime(), to: addDays(dayOf(days.toDay), 1).getTime() };
}

/** The anchor of the period before (`step` −1) or after (+1) the one holding `anchor`. */
export function shiftAnchor(period: Period, anchor: string, step: -1 | 1): string {
  const d = dayOf(anchor);
  switch (period) {
    case 'day':
      return localDay(addDays(d, step));
    case 'week':
      return localDay(addDays(d, 7 * step));
    case 'month':
      return localDay(new Date(d.getFullYear(), d.getMonth() + step, 1));
    case 'custom':
      return anchor;
  }
}

/** The local day of an instant. */
export const dayOfMoment = (ms: number) => localDay(new Date(ms));

/** Today, "YYYY-MM-DD", local. */
export const today = () => localDay(new Date());

let formats: {
  locale: string | undefined;
  weekdayDay: Intl.DateTimeFormat;
  day: Intl.DateTimeFormat;
  month: Intl.DateTimeFormat;
  time: Intl.DateTimeFormat;
  shortDay: Intl.DateTimeFormat;
} | null = null;

function formatters() {
  const locale = dateLocale();
  if (!formats || formats.locale !== locale) {
    formats = {
      locale,
      weekdayDay: new Intl.DateTimeFormat(locale, { weekday: 'long', day: 'numeric', month: 'short', year: 'numeric' }),
      day: new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short', year: 'numeric' }),
      month: new Intl.DateTimeFormat(locale, { month: 'long', year: 'numeric' }),
      time: new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit' }),
      shortDay: new Intl.DateTimeFormat(locale, { weekday: 'short', day: 'numeric', month: 'numeric' }),
    };
  }
  return formats;
}

/** "Thursday, 4 Dec 2026" */
export const formatWeekdayDay = (iso: string) => formatters().weekdayDay.format(dayOf(iso));

/** "December 2026" */
export const formatMonth = (iso: string) => formatters().month.format(dayOf(iso));

/** "1 – 7 Dec 2026" (one day: "4 Dec 2026"). */
export function formatDays({ fromDay, toDay }: DayRange): string {
  const f = formatters().day;
  if (fromDay === toDay) return f.format(dayOf(fromDay));
  // formatRange shares what both ends have in common ("1 – 7 Dec 2026"); older engines lack it.
  const range = (f as Intl.DateTimeFormat & { formatRange?: (a: Date, b: Date) => string }).formatRange;
  return range ? range.call(f, dayOf(fromDay), dayOf(toDay)) : `${f.format(dayOf(fromDay))} – ${f.format(dayOf(toDay))}`;
}

/** "09:12" */
export const formatTime = (ms: number) => formatters().time.format(new Date(ms));

/** "Thu, 4/12": a day inside a longer range. */
export const formatShortDay = (iso: string) => formatters().shortDay.format(dayOf(iso));
