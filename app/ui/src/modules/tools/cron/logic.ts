// Cron expressions for the Cron Parser tool. The fields are read here, one by one, so that a mistake is named in the
// field's own terms ("Hour 25 is out of range") rather than in cron-parser's; cron-parser then lists the next runs in
// a time zone and cronstrue says the whole schedule in words, in the UI's language. Pure functions, no DOM.
import { CronExpressionParser } from 'cron-parser';
import cronstrue from 'cronstrue';
// Only the languages of the UI (cronstrue/i18n would bring every language it has). Each file adds itself to cronstrue.
import 'cronstrue/locales/vi';
import 'cronstrue/locales/zh_CN';

export type FieldId = 'second' | 'minute' | 'hour' | 'dayOfMonth' | 'month' | 'dayOfWeek';

const FIVE: readonly FieldId[] = ['minute', 'hour', 'dayOfMonth', 'month', 'dayOfWeek'];
const SIX: readonly FieldId[] = ['second', ...FIVE];

/** The numbers a field takes. Day of week 7 is Sunday, like 0. */
export const BOUNDS: Readonly<Record<FieldId, { min: number; max: number }>> = {
  second: { min: 0, max: 59 },
  minute: { min: 0, max: 59 },
  hour: { min: 0, max: 23 },
  dayOfMonth: { min: 1, max: 31 },
  month: { min: 1, max: 12 },
  dayOfWeek: { min: 0, max: 7 },
};

export const MONTH_NAMES = ['JAN', 'FEB', 'MAR', 'APR', 'MAY', 'JUN', 'JUL', 'AUG', 'SEP', 'OCT', 'NOV', 'DEC'] as const;
export const DAY_NAMES = ['SUN', 'MON', 'TUE', 'WED', 'THU', 'FRI', 'SAT'] as const;

/** The macros cron knows, as the five fields they stand for. */
export const MACROS: Readonly<Record<string, string>> = {
  '@yearly': '0 0 1 1 *',
  '@annually': '0 0 1 1 *',
  '@monthly': '0 0 1 * *',
  '@weekly': '0 0 * * 0',
  '@daily': '0 0 * * *',
  '@midnight': '0 0 * * *',
  '@hourly': '0 * * * *',
};

/** One item of a field's comma-separated list, as read. Days of the week are 0–6 here (7 is read as 0). */
export type Item =
  /** `*` */
  | { kind: 'any' }
  /** `?`: no particular day (the other day field decides). */
  | { kind: 'none' }
  | { kind: 'value'; value: number }
  | { kind: 'range'; from: number; to: number }
  /** `*\/n`, `a/n` or `a-b/n`. */
  | { kind: 'step'; from: number; to: number; step: number }
  /** `L` in day of month. */
  | { kind: 'last' }
  /** `5L` in day of week: the last Friday of the month. */
  | { kind: 'lastWeekday'; day: number }
  /** `5#2` in day of week: the second Friday of the month. */
  | { kind: 'nth'; day: number; nth: number };

export interface Field {
  id: FieldId;
  /** As typed. */
  text: string;
  items: Item[];
}

export interface Schedule {
  /** What cron-parser and cronstrue are given: the macro's fields, or the fields as typed (upper case, one space apart). */
  expression: string;
  /** The macro typed (lower case), when it was one. */
  macro: string | null;
  /** Six fields: seconds first. */
  seconds: boolean;
  fields: Field[];
  /** Day of month and day of week are both restricted: a day that matches either one runs (as standard cron does). */
  eitherDay: boolean;
}

/** Why the expression can't be read, or has no runs; the view words it (S.tool.cron.errors). */
export type CronError =
  | { code: 'tooFew'; count: number }
  | { code: 'tooMany'; count: number }
  | { code: 'yearField' }
  | { code: 'unknownMacro'; macro: string }
  | { code: 'macroAlone'; macro: string }
  | { code: 'reboot' }
  | { code: 'emptyItem'; field: FieldId }
  | { code: 'outOfRange'; field: FieldId; value: number }
  | { code: 'badValue'; field: FieldId; token: string }
  | { code: 'badName'; field: 'month' | 'dayOfWeek'; token: string }
  /** `range` as typed ("22-2"); `split`: the same days or hours as two ranges that go forwards ("22-23,0-2"). */
  | { code: 'backwards'; field: FieldId; range: string; split: string }
  | { code: 'badStep'; field: FieldId; token: string }
  | { code: 'questionMark'; field: FieldId }
  | { code: 'badL'; field: FieldId }
  | { code: 'badHash'; field: FieldId }
  | { code: 'unsupported'; field: FieldId; char: 'W' | 'H' }
  /** No date ever matches (30 February). */
  | { code: 'never' }
  /** cron-parser refused it for a reason not checked here: its own message. */
  | { code: 'failed'; message: string };

export type ParseResult = { ok: true; schedule: Schedule } | { ok: false; error: CronError };

class Fail {
  constructor(readonly error: CronError) {}
}

const isDayField = (id: FieldId) => id === 'dayOfMonth' || id === 'dayOfWeek';

/** A number or, in month and day of week, a three-letter name. */
function readValue(id: FieldId, token: string): number {
  if (/^\d+$/.test(token)) {
    const n = Number(token);
    if (n < BOUNDS[id].min || n > BOUNDS[id].max) throw new Fail({ code: 'outOfRange', field: id, value: n });
    return n;
  }
  if ((id === 'month' || id === 'dayOfWeek') && /^[a-z]+$/i.test(token)) {
    const names: readonly string[] = id === 'month' ? MONTH_NAMES : DAY_NAMES;
    const i = names.indexOf(token.toUpperCase());
    if (i < 0) throw new Fail({ code: 'badName', field: id, token });
    return id === 'month' ? i + 1 : i;
  }
  throw new Fail({ code: 'badValue', field: id, token });
}

/** "a-b", going forwards. */
function readRange(id: FieldId, token: string, whole: string): [number, number] {
  const parts = token.split('-');
  if (parts.length !== 2) throw new Fail({ code: 'badValue', field: id, token: whole });
  const from = readValue(id, parts[0]);
  const to = readValue(id, parts[1]);
  if (from > to) {
    // Wrapping round the end, as two ranges: names stay names.
    const named = /^[a-z]/i.test(parts[0]);
    const top = id === 'dayOfWeek' ? 6 : BOUNDS[id].max;
    const bottom = BOUNDS[id].min;
    const name = (n: number) => (!named ? String(n) : id === 'month' ? MONTH_NAMES[n - 1] : DAY_NAMES[n]);
    throw new Fail({ code: 'backwards', field: id, range: token, split: `${parts[0]}-${name(top)},${name(bottom)}-${parts[1]}` });
  }
  return [from, to];
}

function readItem(id: FieldId, token: string, alone: boolean): Item {
  const { min, max } = BOUNDS[id];
  if (token === '') throw new Fail({ code: 'emptyItem', field: id });
  // Quartz's nearest weekday and Jenkins' hashed values: cron-parser reads neither the standard way.
  if (id === 'dayOfMonth' && /^(\d+|L)W$/i.test(token)) throw new Fail({ code: 'unsupported', field: id, char: 'W' });
  if (/^H(\(\d+-\d+\))?(\/\d+)?$/i.test(token)) throw new Fail({ code: 'unsupported', field: id, char: 'H' });
  if (token === '?') {
    if (!isDayField(id) || !alone) throw new Fail({ code: 'questionMark', field: id });
    return { kind: 'none' };
  }
  if (token.includes('#')) {
    const m = /^([^#]+)#(\d)$/.exec(token);
    if (id !== 'dayOfWeek' || !m || !alone) throw new Fail({ code: 'badHash', field: id });
    const day = readValue(id, m[1]) % 7;
    const nth = Number(m[2]);
    if (nth < 1 || nth > 5) throw new Fail({ code: 'badHash', field: id });
    return { kind: 'nth', day, nth };
  }
  // L: the last day (day of month) or the last such weekday (day of week). JUL is a month, not an L.
  if (id === 'dayOfMonth' && token.toUpperCase() === 'L') return { kind: 'last' };
  if (id === 'dayOfWeek') {
    const m = /^(\d+|[a-z]{3})L$/i.exec(token);
    if (m) return { kind: 'lastWeekday', day: readValue(id, m[1]) % 7 };
  }
  if (id !== 'month' && /L/i.test(token)) throw new Fail({ code: 'badL', field: id });

  const slash = token.split('/');
  if (slash.length > 2) throw new Fail({ code: 'badStep', field: id, token });
  if (slash.length === 2) {
    const [base, by] = slash;
    if (!/^\d+$/.test(by) || Number(by) === 0) throw new Fail({ code: 'badStep', field: id, token });
    const step = Number(by);
    if (base === '*') return { kind: 'step', from: min, to: id === 'dayOfWeek' ? 6 : max, step };
    if (base.includes('-')) {
      const [from, to] = readRange(id, base, token);
      return { kind: 'step', from, to, step };
    }
    return { kind: 'step', from: readValue(id, base), to: max, step };
  }
  if (token === '*') return { kind: 'any' };
  if (token.includes('-')) {
    const [from, to] = readRange(id, token, token);
    return { kind: 'range', from, to };
  }
  return { kind: 'value', value: readValue(id, token) };
}

function readField(id: FieldId, text: string): Field {
  const tokens = text.split(',');
  return { id, text, items: tokens.map((token) => readItem(id, token, tokens.length === 1)) };
}

const unrestricted = (field: Field) => field.text === '*' || field.text === '?';

/** Reads a cron expression: five fields, six with seconds first, or a macro. `null` for a blank input. */
export function parseCron(input: string): ParseResult | null {
  const words = input.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return null;
  let macro: string | null = null;
  let tokens = words;
  if (words[0].startsWith('@')) {
    macro = words[0].toLowerCase();
    if (macro === '@reboot') return { ok: false, error: { code: 'reboot' } };
    if (!(macro in MACROS)) return { ok: false, error: { code: 'unknownMacro', macro: words[0] } };
    if (words.length > 1) return { ok: false, error: { code: 'macroAlone', macro: words[0] } };
    tokens = MACROS[macro].split(' ');
  }
  if (tokens.length < 5) return { ok: false, error: { code: 'tooFew', count: tokens.length } };
  if (tokens.length > 6) return { ok: false, error: { code: 'tooMany', count: tokens.length } };
  // AWS and Quartz write a year last; here a sixth field means seconds first, and no weekday has four digits.
  if (tokens.length === 6 && /^\d{4}/.test(tokens[5])) return { ok: false, error: { code: 'yearField' } };
  const ids = tokens.length === 6 ? SIX : FIVE;
  try {
    const fields = tokens.map((text, i) => readField(ids[i], text));
    const day = fields[fields.length - 3];
    const weekday = fields[fields.length - 1];
    return {
      ok: true,
      schedule: {
        expression: tokens.join(' ').toUpperCase(),
        macro,
        seconds: tokens.length === 6,
        fields,
        eitherDay: !unrestricted(day) && !unrestricted(weekday),
      },
    };
  } catch (e) {
    if (e instanceof Fail) return { ok: false, error: e.error };
    throw e;
  }
}

export type RunsResult = { ok: true; runs: number[] } | { ok: false; error: CronError };

function libraryError(e: unknown): CronError {
  const message = e instanceof Error ? e.message : String(e);
  // The day never comes in the months asked for (30 February), or no match within cron-parser's search.
  return /explicit day of month|loop limit/i.test(message) ? { code: 'never' } : { code: 'failed', message };
}

/** The next `count` runs after `from` (milliseconds since 1970), as `zone`'s clocks show the schedule. */
export function nextRuns(expression: string, zone: string, from: number, count: number): RunsResult {
  let schedule;
  try {
    schedule = CronExpressionParser.parse(expression, { tz: zone, currentDate: new Date(from) });
  } catch (e) {
    return { ok: false, error: libraryError(e) };
  }
  const runs: number[] = [];
  try {
    while (runs.length < count) runs.push(schedule.next().getTime());
  } catch (e) {
    // The runs found before the search gave up still stand.
    if (runs.length === 0) return { ok: false, error: libraryError(e) };
  }
  return { ok: true, runs };
}

const CRONSTRUE_LOCALES: Readonly<Record<string, string>> = { vi: 'vi', 'zh-CN': 'zh_CN' };

/** Whether `locale` (undefined: the computer's regional format) writes the time of day on a 24-hour clock. */
export function uses24Hours(locale: string | undefined): boolean {
  try {
    const cycle = new Intl.DateTimeFormat(locale, { hour: 'numeric' }).resolvedOptions().hourCycle;
    return cycle === 'h23' || cycle === 'h24';
  } catch {
    return true;
  }
}

/**
 * The schedule in words (cronstrue) in `language` (a UI locale: en, vi, zh-CN), on a 24-hour clock or not; `null` if
 * it can't say.
 */
export function describeCron(expression: string, language: string, hours24 = uses24Hours(language)): string | null {
  try {
    return cronstrue.toString(expression, {
      locale: CRONSTRUE_LOCALES[language] ?? 'en',
      use24HourTimeFormat: hours24,
      throwExceptionOnParseError: true,
    });
  } catch {
    return null;
  }
}

/** How the breakdown says a field, in the tool's text (S.tool.cron). */
export interface FieldWords {
  all: string;
  values: (list: string, count: number) => string;
  through: (from: string, to: string) => string;
  /** Numeric fields only: "every 5 minutes". */
  every?: (n: number) => string;
}

export interface MeaningWords {
  fields: Record<FieldId, FieldWords>;
  noSpecific: string;
  lastDay: string;
  lastWeekday: (day: string) => string;
  nthWeekday: (nth: number, day: string) => string;
  stepWithin: (every: string, from: string, to: string) => string;
}

/** Month (1–12) and weekday (0–6) names in `locale`, as Intl writes them. */
export function calendarNames(locale: string | undefined): { month: (m: number) => string; day: (d: number) => string } {
  const months = new Intl.DateTimeFormat(locale, { month: 'long', timeZone: 'UTC' });
  const days = new Intl.DateTimeFormat(locale, { weekday: 'long', timeZone: 'UTC' });
  // 1 January 2023 was a Sunday.
  return { month: (m) => months.format(Date.UTC(2021, m - 1, 1)), day: (d) => days.format(Date.UTC(2023, 0, 1 + (d % 7))) };
}

/** What one field asks for, in words ("minutes 0 and 30", "Monday through Friday"). */
export function describeField(field: Field, words: MeaningWords, locale: string | undefined): string {
  const w = words.fields[field.id];
  const list = new Intl.ListFormat(locale, { type: 'conjunction' });
  const names = calendarNames(locale);
  const named = field.id === 'month' || field.id === 'dayOfWeek';
  const show = (n: number) => (field.id === 'month' ? names.month(n) : field.id === 'dayOfWeek' ? names.day(n) : String(n));
  const phrases: string[] = [];
  // Single values gather into one phrase, where the first of them was.
  const singles: number[] = [];
  let singlesAt = -1;
  const single = (n: number) => {
    const v = field.id === 'dayOfWeek' ? n % 7 : n;
    if (singlesAt < 0) {
      singlesAt = phrases.length;
      phrases.push('');
    }
    if (!singles.includes(v)) singles.push(v);
  };
  const { min, max } = BOUNDS[field.id];
  for (const item of field.items) {
    switch (item.kind) {
      case 'any':
        phrases.push(w.all);
        break;
      case 'none':
        phrases.push(words.noSpecific);
        break;
      case 'last':
        phrases.push(words.lastDay);
        break;
      case 'lastWeekday':
        phrases.push(words.lastWeekday(names.day(item.day)));
        break;
      case 'nth':
        phrases.push(words.nthWeekday(item.nth, names.day(item.day)));
        break;
      case 'value':
        single(item.value);
        break;
      case 'range':
        phrases.push(w.through(show(item.from), show(item.to)));
        break;
      case 'step':
        // A step past the end of its range only ever hits the start; names read better listed than stepped.
        if (item.step > item.to - item.from) single(item.from);
        else if (named || !w.every) for (let n = item.from; n <= item.to; n += item.step) single(n);
        else if (item.from === min && item.to === max) phrases.push(w.every(item.step));
        else phrases.push(words.stepWithin(w.every(item.step), String(item.from), String(item.to)));
        break;
    }
  }
  if (singlesAt >= 0) phrases[singlesAt] = w.values(list.format(singles.map(show)), singles.length);
  return list.format(phrases);
}
