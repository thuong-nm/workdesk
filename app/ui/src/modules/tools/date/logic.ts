// Moments for the Date tool: reading a Unix timestamp or a written date, a time zone's offset at a moment (from the
// IANA data the system's Intl has), and the ways of writing a moment down. Pure functions, no DOM.

/** How a number is read: Auto decides by its size. */
export type Unit = 'auto' | 's' | 'ms';

/** What the input was taken to be. */
export type ReadAs = 's' | 'ms' | 'us' | 'ns' | 'iso' | 'isoInZone' | 'text';

export type MomentResult =
  | { ok: true; ms: number; readAs: ReadAs }
  /**
   * `invalid`: no form this tool reads; `badField`: ISO 8601 with a month, day, hour, minute, second or offset that
   * doesn't exist; `outOfRange`: a date JavaScript can't hold (about 275 000 years either side of 1970).
   */
  | { ok: false; error: 'invalid' | 'badField' | 'outOfRange' };

const DAY = 86_400_000;
/** The furthest a `Date` reaches, less a day so that adding a zone's offset stays inside. */
export const MAX_MS = 8.64e15 - DAY;

const NUMBER = /^[+-]?\d+(?:\.\d+)?$/;
const ISO =
  /^([+-]\d{6}|\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2})(?:[.,](\d+))?)?)?\s*(Z|[+-]\d{2}(?::?\d{2})?)?$/i;

/** Milliseconds since 1970 of a UTC calendar date and time (years 0–99 are those years, not 19xx). */
export function utcMs(year: number, month: number, day: number, hour = 0, minute = 0, second = 0, ms = 0): number {
  const d = new Date(0);
  d.setUTCFullYear(year, month - 1, day);
  d.setUTCHours(hour, minute, second, ms);
  return d.getTime();
}

const isLeap = (y: number) => (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
export const daysInYear = (y: number) => (isLeap(y) ? 366 : 365);
const daysInMonth = (y: number, m: number) => [31, isLeap(y) ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m - 1];

const floorMod = (n: number, m: number) => ((n % m) + m) % m;

const formatters = new Map<string, Intl.DateTimeFormat>();

function partsFormatter(zone: string): Intl.DateTimeFormat {
  let f = formatters.get(zone);
  if (!f) {
    f = new Intl.DateTimeFormat('en-US', {
      timeZone: zone,
      hourCycle: 'h23',
      era: 'short',
      year: 'numeric',
      month: 'numeric',
      day: 'numeric',
      hour: 'numeric',
      minute: 'numeric',
      second: 'numeric',
    });
    formatters.set(zone, f);
  }
  return f;
}

/** Whether the system knows `zone` (an IANA name such as "Asia/Ho_Chi_Minh", or "UTC"). */
export function isValidZone(zone: string): boolean {
  try {
    partsFormatter(zone);
    return true;
  } catch {
    return false;
  }
}

/** The computer's own time zone. */
export function localZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  } catch {
    return 'UTC';
  }
}

/** What a system without `Intl.supportedValuesOf` offers: the zones most people need. */
const FALLBACK_ZONES = [
  'Africa/Cairo',
  'Africa/Johannesburg',
  'Africa/Lagos',
  'America/Anchorage',
  'America/Chicago',
  'America/Denver',
  'America/Los_Angeles',
  'America/Mexico_City',
  'America/New_York',
  'America/Sao_Paulo',
  'America/Toronto',
  'Asia/Bangkok',
  'Asia/Dubai',
  'Asia/Ho_Chi_Minh',
  'Asia/Hong_Kong',
  'Asia/Jakarta',
  'Asia/Kolkata',
  'Asia/Manila',
  'Asia/Seoul',
  'Asia/Shanghai',
  'Asia/Singapore',
  'Asia/Taipei',
  'Asia/Tokyo',
  'Australia/Melbourne',
  'Australia/Sydney',
  'Europe/Amsterdam',
  'Europe/Berlin',
  'Europe/Istanbul',
  'Europe/London',
  'Europe/Madrid',
  'Europe/Moscow',
  'Europe/Paris',
  'Pacific/Auckland',
  'Pacific/Honolulu',
];

/** Every IANA time zone the system knows, UTC first. */
export function timeZones(): string[] {
  const supported = typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : FALLBACK_ZONES;
  return ['UTC', ...supported.filter((z) => z !== 'UTC')];
}

/** How far `zone`'s clocks are ahead of UTC at moment `ms` (negative: behind), in milliseconds. */
export function zoneOffset(ms: number, zone: string): number {
  const parts = partsFormatter(zone).formatToParts(new Date(ms));
  const get = (type: Intl.DateTimeFormatPartTypes) => Number(parts.find((p) => p.type === type)?.value ?? 0);
  const era = parts.find((p) => p.type === 'era')?.value ?? '';
  const year = /^B/i.test(era) ? 1 - get('year') : get('year');
  const wall = utcMs(year, get('month'), get('day'), get('hour') % 24, get('minute'), get('second'));
  return wall - (ms - floorMod(ms, 1000));
}

/**
 * The moment a clock in `zone` shows `wall` (a date and time written as if it were UTC). A time skipped when the
 * clocks go forward is read as that much later; a time that happens twice when they go back is the first one (as
 * Temporal's "compatible" does).
 */
export function wallToMs(wall: number, zone: string): number {
  const before = zoneOffset(wall - DAY, zone);
  const after = zoneOffset(wall + DAY, zone);
  const fits = (ms: number) => zoneOffset(ms, zone) === wall - ms;
  const first = wall - before;
  const second = wall - after;
  if (fits(first) && fits(second)) return Math.min(first, second);
  if (fits(first)) return first;
  if (fits(second)) return second;
  return first;
}

/** Reads a number as seconds, milliseconds, microseconds or nanoseconds since 1970. */
function readNumber(text: string, unit: Unit): MomentResult {
  const [whole] = text.split('.');
  const magnitude = Math.abs(Number(whole));
  const as: ReadAs = unit !== 'auto' ? unit : magnitude < 1e11 ? 's' : magnitude < 1e14 ? 'ms' : magnitude < 1e17 ? 'us' : 'ns';
  let ms: number;
  if (as === 's') ms = Math.round(Number(text) * 1000);
  else if (as === 'ms') ms = Math.round(Number(text));
  else {
    // Exact integer division: a nanosecond count is beyond what a double holds exactly.
    const n = BigInt(whole);
    const d = as === 'us' ? 1000n : 1_000_000n;
    const q = n / d;
    ms = Number(n < 0n && q * d !== n ? q - 1n : q);
  }
  return Math.abs(ms) > MAX_MS ? { ok: false, error: 'outOfRange' } : { ok: true, ms, readAs: as };
}

/**
 * Reads a moment: a Unix timestamp, ISO 8601 (with an offset, or without one: then it is the time in `zone`), or
 * anything else `Date` reads (RFC 2822 and the like). `null` for a blank input.
 */
export function parseMoment(input: string, unit: Unit, zone: string): MomentResult | null {
  const text = input.trim();
  if (!text) return null;
  if (NUMBER.test(text)) return readNumber(text, unit);

  const m = ISO.exec(text);
  if (m) {
    const [, y, mo, d, h = '0', mi = '0', s = '0', frac = '', offset] = m;
    const year = Number(y);
    const month = Number(mo);
    const day = Number(d);
    if (month < 1 || month > 12 || day < 1 || day > daysInMonth(year, month)) return { ok: false, error: 'badField' };
    if (Number(h) > 23 || Number(mi) > 59 || Number(s) > 59) return { ok: false, error: 'badField' };
    const wall = utcMs(year, month, day, Number(h), Number(mi), Number(s), Number(frac.slice(0, 3).padEnd(3, '0')));
    if (Math.abs(wall) > MAX_MS) return { ok: false, error: 'outOfRange' };
    if (!offset) return { ok: true, ms: wallToMs(wall, zone), readAs: 'isoInZone' };
    if (offset.toUpperCase() === 'Z') return { ok: true, ms: wall, readAs: 'iso' };
    const digits = offset.slice(1).replace(':', '');
    const oh = Number(digits.slice(0, 2));
    const om = Number(digits.slice(2) || '0');
    if (oh > 23 || om > 59) return { ok: false, error: 'badField' };
    const sign = offset[0] === '-' ? -1 : 1;
    return { ok: true, ms: wall - sign * (oh * 60 + om) * 60_000, readAs: 'iso' };
  }

  const ms = Date.parse(text);
  if (Number.isNaN(ms)) return { ok: false, error: 'invalid' };
  return Math.abs(ms) > MAX_MS ? { ok: false, error: 'outOfRange' } : { ok: true, ms, readAs: 'text' };
}

const pad = (n: number, width: number) => String(n).padStart(width, '0');

/** An offset as "+07:00" ("+00:00" for none; seconds only when a historical offset has them). */
export function formatOffset(offset: number): string {
  const sign = offset < 0 ? '-' : '+';
  const total = Math.round(Math.abs(offset) / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return `${sign}${pad(h, 2)}:${pad(m, 2)}${s ? `:${pad(s, 2)}` : ''}`;
}

/**
 * ISO 8601: the clock time at `offset` from UTC, then "Z" (`zulu`, for UTC) or the offset. Milliseconds only when
 * there are some; years outside 0–9999 in the expanded six-digit form.
 */
export function isoString(ms: number, offset: number, zulu = false): string {
  const d = new Date(ms + offset);
  const y = d.getUTCFullYear();
  const year = y >= 0 && y <= 9999 ? pad(y, 4) : `${y < 0 ? '-' : '+'}${pad(Math.abs(y), 6)}`;
  const millis = d.getUTCMilliseconds();
  const time = `${pad(d.getUTCHours(), 2)}:${pad(d.getUTCMinutes(), 2)}:${pad(d.getUTCSeconds(), 2)}${millis ? `.${pad(millis, 3)}` : ''}`;
  return `${year}-${pad(d.getUTCMonth() + 1, 2)}-${pad(d.getUTCDate(), 2)}T${time}${zulu && offset === 0 ? 'Z' : formatOffset(offset)}`;
}

/** The calendar date a clock in a zone shows: year, month (1–12), day. */
export interface CivilDate {
  year: number;
  month: number;
  day: number;
}

export function civilDate(ms: number, offset: number): CivilDate {
  const d = new Date(ms + offset);
  return { year: d.getUTCFullYear(), month: d.getUTCMonth() + 1, day: d.getUTCDate() };
}

/** The ISO week date: the week-numbering year, the week (1–53) and the day (Monday 1 … Sunday 7). */
export function isoWeek({ year, month, day }: CivilDate): { year: number; week: number; day: number } {
  const date = utcMs(year, month, day);
  const weekday = floorMod(new Date(date).getUTCDay() + 6, 7) + 1;
  const thursday = date + (4 - weekday) * DAY;
  const weekYear = new Date(thursday).getUTCFullYear();
  const week = 1 + Math.floor((thursday - utcMs(weekYear, 1, 1)) / DAY / 7);
  return { year: weekYear, week, day: weekday };
}

/** "2026-W50-2". */
export function isoWeekString(date: CivilDate): string {
  const w = isoWeek(date);
  const year = w.year >= 0 && w.year <= 9999 ? pad(w.year, 4) : `${w.year < 0 ? '-' : '+'}${pad(Math.abs(w.year), 6)}`;
  return `${year}-W${pad(w.week, 2)}-${w.day}`;
}

/** The day of the year, 1 to 365 (366 in a leap year). */
export const dayOfYear = ({ year, month, day }: CivilDate) => Math.round((utcMs(year, month, day) - utcMs(year, 1, 1)) / DAY) + 1;

/** How often the Date view's clock ticks (ms): a moment closer than this to it reads as "now". */
export const NOW_WITHIN = 10_000;

/**
 * How far `ms` is from `now`, in the largest unit that fits, rounded: the input of Intl.RelativeTimeFormat. Less than
 * `NOW_WITHIN` away is "now", because the view's clock only ticks that often (a moment just filled by Now would
 * otherwise read "in 1 second").
 */
export function relativeParts(ms: number, now: number): { value: number; unit: Intl.RelativeTimeFormatUnit } {
  const seconds = (ms - now) / 1000;
  const abs = Math.abs(seconds);
  const round = (n: number) => Math.round(n) || 0;
  if (abs < NOW_WITHIN / 1000) return { value: 0, unit: 'second' };
  if (abs < 60) return { value: round(seconds), unit: 'second' };
  if (abs < 3600) return { value: round(seconds / 60), unit: 'minute' };
  if (abs < 86_400) return { value: round(seconds / 3600), unit: 'hour' };
  if (abs < 7 * 86_400) return { value: round(seconds / 86_400), unit: 'day' };
  if (abs < 30 * 86_400) return { value: round(seconds / (7 * 86_400)), unit: 'week' };
  if (abs < 365 * 86_400) return { value: round(seconds / (30.436875 * 86_400)), unit: 'month' };
  return { value: round(seconds / (365.2425 * 86_400)), unit: 'year' };
}

/** RFC 2822 in GMT, which is also the HTTP date: "Tue, 08 Dec 2026 10:30:00 GMT". */
export const httpDate = (ms: number) => new Date(ms).toUTCString();

/** Whole seconds since 1970 (rounded down, so a moment before 1970 with milliseconds goes one second earlier). */
export const unixSeconds = (ms: number) => Math.floor(ms / 1000);
