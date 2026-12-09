import { describe, expect, it } from 'vitest';
import { describeCron, describeField, nextRuns, parseCron, type CronError, type Schedule } from './logic';
import { en, vi } from './strings';

const read = (text: string): Schedule => {
  const r = parseCron(text);
  if (!r?.ok) throw new Error(`not read: ${JSON.stringify(r)}`);
  return r.schedule;
};
const errorOf = (text: string): CronError => {
  const r = parseCron(text);
  if (!r || r.ok) throw new Error(`read: ${text}`);
  return r.error;
};
const iso = (ms: number[]) => ms.map((m) => new Date(m).toISOString());
const FROM = Date.UTC(2026, 11, 8, 10, 0, 0); // Tuesday 8 December 2026, 10:00 UTC

describe('reading an expression', () => {
  it('reads five fields, six with seconds first, and macros', () => {
    const five = read(' */5   9-17 * * mon-fri ');
    expect(five.seconds).toBe(false);
    expect(five.expression).toBe('*/5 9-17 * * MON-FRI');
    expect(five.fields.map((f) => f.id)).toEqual(['minute', 'hour', 'dayOfMonth', 'month', 'dayOfWeek']);
    expect(five.fields[4].items).toEqual([{ kind: 'range', from: 1, to: 5 }]);

    const six = read('30 */2 * * * *');
    expect(six.seconds).toBe(true);
    expect(six.fields[0]).toMatchObject({ id: 'second', items: [{ kind: 'value', value: 30 }] });

    const daily = read('@DAILY');
    expect(daily).toMatchObject({ macro: '@daily', expression: '0 0 * * *', seconds: false });
    expect(read('@yearly').expression).toBe('0 0 1 1 *');
    expect(read('@hourly').expression).toBe('0 * * * *');
  });

  it('reads lists, steps, names, L and #', () => {
    expect(read('0,15,30-40,*/20 * * * *').fields[0].items).toEqual([
      { kind: 'value', value: 0 },
      { kind: 'value', value: 15 },
      { kind: 'range', from: 30, to: 40 },
      { kind: 'step', from: 0, to: 59, step: 20 },
    ]);
    expect(read('5/10 * * * *').fields[0].items).toEqual([{ kind: 'step', from: 5, to: 59, step: 10 }]);
    expect(read('* * 15,L JUL,dec ?').fields.slice(2).map((f) => f.items)).toEqual([
      [{ kind: 'value', value: 15 }, { kind: 'last' }],
      [{ kind: 'value', value: 7 }, { kind: 'value', value: 12 }],
      [{ kind: 'none' }],
    ]);
    expect(read('0 0 * * FRIL').fields[4].items).toEqual([{ kind: 'lastWeekday', day: 5 }]);
    expect(read('0 0 * * 7#2').fields[4].items).toEqual([{ kind: 'nth', day: 0, nth: 2 }]);
  });

  it('knows when both day fields are set (either one runs)', () => {
    expect(read('0 0 1 * 1').eitherDay).toBe(true);
    expect(read('0 0 1 * *').eitherDay).toBe(false);
    expect(read('0 0 ? * MON').eitherDay).toBe(false);
  });

  it('gives nothing for a blank input', () => {
    expect(parseCron('  ')).toBeNull();
  });
});

describe('what is not a cron expression', () => {
  it('counts the fields', () => {
    expect(errorOf('* * * *')).toEqual({ code: 'tooFew', count: 4 });
    expect(errorOf('*/5 * * * * /usr/bin/backup --now')).toEqual({ code: 'tooMany', count: 7 });
    expect(errorOf('0 0 12 * * ? 2027')).toEqual({ code: 'tooMany', count: 7 });
    expect(errorOf('0 12 * * ? 2027')).toEqual({ code: 'yearField' });
  });

  it('knows the macros', () => {
    expect(errorOf('@reboot')).toEqual({ code: 'reboot' });
    expect(errorOf('@every')).toEqual({ code: 'unknownMacro', macro: '@every' });
    expect(errorOf('@daily /bin/job')).toEqual({ code: 'macroAlone', macro: '@daily' });
  });

  it('names the field and the value at fault', () => {
    expect(errorOf('0 25 * * *')).toEqual({ code: 'outOfRange', field: 'hour', value: 25 });
    expect(errorOf('60 * * * *')).toEqual({ code: 'outOfRange', field: 'minute', value: 60 });
    expect(errorOf('0 0 0 * *')).toEqual({ code: 'outOfRange', field: 'dayOfMonth', value: 0 });
    expect(errorOf('0 0 * 13 *')).toEqual({ code: 'outOfRange', field: 'month', value: 13 });
    expect(errorOf('0 0 * * 8')).toEqual({ code: 'outOfRange', field: 'dayOfWeek', value: 8 });
    expect(errorOf('61 0 0 * * *')).toEqual({ code: 'outOfRange', field: 'second', value: 61 });
    expect(errorOf('0 x * * *')).toEqual({ code: 'badValue', field: 'hour', token: 'x' });
    expect(errorOf('0 0 * FOO *')).toEqual({ code: 'badName', field: 'month', token: 'FOO' });
    expect(errorOf('0 0 * * MONDAY')).toEqual({ code: 'badName', field: 'dayOfWeek', token: 'MONDAY' });
    expect(errorOf('1,,2 * * * *')).toEqual({ code: 'emptyItem', field: 'minute' });
    expect(errorOf('0 0 * * 1,')).toEqual({ code: 'emptyItem', field: 'dayOfWeek' });
  });

  it('turns a backwards range into two that go forwards', () => {
    expect(errorOf('0 22-2 * * *')).toEqual({ code: 'backwards', field: 'hour', range: '22-2', split: '22-23,0-2' });
    expect(errorOf('0 0 * * FRI-MON')).toEqual({ code: 'backwards', field: 'dayOfWeek', range: 'FRI-MON', split: 'FRI-SAT,SUN-MON' });
    expect(errorOf('0 0 * NOV-FEB *')).toMatchObject({ split: 'NOV-DEC,JAN-FEB' });
    expect(errorOf('0 0 * * 5-1/2')).toMatchObject({ code: 'backwards', range: '5-1', split: '5-6,0-1' });
  });

  it('checks steps, ?, L, # and what cron-parser does not read', () => {
    expect(errorOf('*/0 * * * *')).toEqual({ code: 'badStep', field: 'minute', token: '*/0' });
    expect(errorOf('*/x * * * *')).toMatchObject({ code: 'badStep' });
    expect(errorOf('1/2/3 * * * *')).toMatchObject({ code: 'badStep' });
    expect(errorOf('? * * * *')).toEqual({ code: 'questionMark', field: 'minute' });
    expect(errorOf('0 0 ?,1 * *')).toEqual({ code: 'questionMark', field: 'dayOfMonth' });
    expect(errorOf('0 0 L-3 * *')).toEqual({ code: 'badL', field: 'dayOfMonth' });
    expect(errorOf('0 0 * * L')).toEqual({ code: 'badL', field: 'dayOfWeek' });
    expect(errorOf('0 L * * *')).toEqual({ code: 'badL', field: 'hour' });
    expect(errorOf('0 0 * * 1#6')).toEqual({ code: 'badHash', field: 'dayOfWeek' });
    expect(errorOf('0 0 * * 1#2,3')).toEqual({ code: 'badHash', field: 'dayOfWeek' });
    expect(errorOf('0 0 1#2 * *')).toEqual({ code: 'badHash', field: 'dayOfMonth' });
    expect(errorOf('0 0 15W * *')).toEqual({ code: 'unsupported', field: 'dayOfMonth', char: 'W' });
    expect(errorOf('H * * * *')).toEqual({ code: 'unsupported', field: 'minute', char: 'H' });
    // WED and THU hold a W and an H, JUL an L: they are names, not the special characters.
    expect(read('0 0 * JUL WED,THU').fields[4].items).toHaveLength(2);
  });
});

describe('the next runs', () => {
  it('lists them in a time zone', () => {
    const r = nextRuns(read('0 9 * * 1-5').expression, 'Asia/Ho_Chi_Minh', FROM, 3);
    expect(r.ok && iso(r.runs)).toEqual(['2026-12-09T02:00:00.000Z', '2026-12-10T02:00:00.000Z', '2026-12-11T02:00:00.000Z']);
    const utc = nextRuns(read('*/20 * * * * *').expression, 'UTC', FROM, 2);
    expect(utc.ok && iso(utc.runs)).toEqual(['2026-12-08T10:00:20.000Z', '2026-12-08T10:00:40.000Z']);
  });

  it('runs on a day that matches either day field when both are set', () => {
    const r = nextRuns(read('0 0 1 * 1').expression, 'UTC', FROM, 4);
    expect(r.ok && iso(r.runs)).toEqual(['2026-12-14T00:00:00.000Z', '2026-12-21T00:00:00.000Z', '2026-12-28T00:00:00.000Z', '2027-01-01T00:00:00.000Z']);
  });

  it('knows the last day, the last weekday and the nth weekday', () => {
    const last = nextRuns(read('0 0 L 2 *').expression, 'UTC', FROM, 2);
    expect(last.ok && iso(last.runs)).toEqual(['2027-02-28T00:00:00.000Z', '2028-02-29T00:00:00.000Z']);
    const friday = nextRuns(read('0 0 * * 5L').expression, 'UTC', FROM, 1);
    expect(friday.ok && iso(friday.runs)).toEqual(['2026-12-25T00:00:00.000Z']);
    const monday = nextRuns(read('0 8 * * MON#1').expression, 'UTC', FROM, 1);
    expect(monday.ok && iso(monday.runs)).toEqual(['2027-01-04T08:00:00.000Z']);
  });

  it('follows daylight saving time', () => {
    // 8 March 2026: New York's clocks go from 2:00 to 3:00, so 9:00 is 13:00 UTC from then on.
    const r = nextRuns(read('0 9 * * *').expression, 'America/New_York', Date.UTC(2026, 2, 7, 12), 2);
    expect(r.ok && iso(r.runs)).toEqual(['2026-03-07T14:00:00.000Z', '2026-03-08T13:00:00.000Z']);
  });

  it('says when a schedule never runs', () => {
    expect(nextRuns(read('0 0 30 2 *').expression, 'UTC', FROM, 5)).toEqual({ ok: false, error: { code: 'never' } });
    expect(nextRuns(read('0 0 31 4,6,9 *').expression, 'UTC', FROM, 5)).toEqual({ ok: false, error: { code: 'never' } });
  });
});

describe('in words', () => {
  it('says the whole schedule in the UI language', () => {
    expect(describeCron('*/5 * * * *', 'en')).toBe('Every 5 minutes');
    expect(describeCron('0 9 * * 1-5', 'vi')).toContain('Thứ 2 đến Thứ 6');
    expect(describeCron('0 9 * * 1-5', 'zh-CN')).toContain('星期一至星期五');
  });

  it('writes the time on the clock asked for', () => {
    expect(describeCron('30 18 * * FRI', 'en', true)).toBe('At 18:30, only on Friday');
    expect(describeCron('30 18 * * FRI', 'en', false)).toBe('At 06:30 PM, only on Friday');
  });

  it('says what each field asks for', () => {
    const say = (text: string, i: number, locale = 'en') => describeField(read(text).fields[i], locale === 'vi' ? vi : en, locale);
    expect(say('*/15 * * * *', 0)).toBe('every 15 minutes');
    expect(say('0,30 * * * *', 0)).toBe('minutes 0 and 30');
    expect(say('5 * * * *', 0)).toBe('minute 5');
    expect(say('0 9-17 * * *', 1)).toBe('hours 9 through 17');
    expect(say('0 8-18/2 * * *', 1)).toBe('every 2 hours from 8 through 18');
    expect(say('*/90 * * * *', 0)).toBe('minute 0');
    expect(say('0 0 1,15,L * *', 2)).toBe('days 1 and 15 and the last day of the month');
    expect(say('0 0 * */3 *', 3)).toBe('January, April, July, and October');
    expect(say('0 0 * * 1-5', 4)).toBe('Monday through Friday');
    expect(say('0 0 * * 5-7', 4)).toBe('Friday through Sunday');
    expect(say('0 0 * * 0,7', 4)).toBe('Sunday');
    expect(say('0 0 * * FRIL', 4)).toBe('the last Friday of the month');
    expect(say('0 0 * * MON#2', 4)).toBe('the second Monday of the month');
    expect(say('0 0 ? * MON', 2)).toBe(en.noSpecific);
    expect(say('0 0 * * *', 4)).toBe('every day of the week');
    expect(say('0 0 * * 1-5', 4, 'vi')).toBe('Thứ Hai đến Thứ Sáu');
    expect(say('0 9,18 * * *', 1, 'vi')).toBe('9 và 18 giờ');
  });
});
