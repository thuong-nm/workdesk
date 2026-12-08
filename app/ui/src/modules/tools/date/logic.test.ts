import { describe, expect, it } from 'vitest';
import {
  dayOfYear,
  formatOffset,
  httpDate,
  isoString,
  isoWeekString,
  parseMoment,
  relativeParts,
  unixSeconds,
  utcMs,
  zoneOffset,
} from './logic';

const H = 3_600_000;
const at = (input: string, zone = 'UTC', unit: 'auto' | 's' | 'ms' = 'auto') => {
  const r = parseMoment(input, unit, zone);
  if (!r?.ok) throw new Error(`not read: ${input}`);
  return r;
};
const errorOf = (input: string) => {
  const r = parseMoment(input, 'auto', 'UTC');
  if (!r || r.ok) throw new Error(`read: ${input}`);
  return r.error;
};

describe('reading a Unix timestamp', () => {
  it('decides the unit by size, or takes the one chosen', () => {
    expect(at('1765190000')).toEqual({ ok: true, ms: 1_765_190_000_000, readAs: 's' });
    expect(at('1765190000123')).toMatchObject({ ms: 1_765_190_000_123, readAs: 'ms' });
    expect(at('1765190000123456')).toMatchObject({ ms: 1_765_190_000_123, readAs: 'us' });
    expect(at('1765190000123456789')).toMatchObject({ ms: 1_765_190_000_123, readAs: 'ns' });
    expect(at('1765190000', 'UTC', 'ms')).toMatchObject({ ms: 1_765_190_000, readAs: 'ms' });
    expect(at('1765190000123', 'UTC', 's')).toMatchObject({ readAs: 's' });
  });

  it('takes fractions of a second and moments before 1970', () => {
    expect(at('1765190000.5').ms).toBe(1_765_190_000_500);
    expect(at('-1').ms).toBe(-1000);
    expect(at('-100000000000000001').ms).toBe(-100_000_000_001);
    expect(at('  0 ').ms).toBe(0);
  });

  it('refuses what a date cannot hold', () => {
    expect(parseMoment('9000000000000', 's', 'UTC')).toEqual({ ok: false, error: 'outOfRange' });
  });
});

describe('reading a written date', () => {
  it('takes ISO 8601 with its own offset', () => {
    expect(at('2026-12-08T17:30:00+07:00', 'America/New_York')).toEqual({ ok: true, ms: utcMs(2026, 12, 8, 10, 30), readAs: 'iso' });
    expect(at('2026-12-08T10:30:00.5Z').ms).toBe(utcMs(2026, 12, 8, 10, 30, 0, 500));
    expect(at('2026-12-08t10:30z').ms).toBe(utcMs(2026, 12, 8, 10, 30));
    expect(at('2026-12-08T05:30:00-0500').ms).toBe(utcMs(2026, 12, 8, 10, 30));
  });

  it('reads a date without an offset as the time in the chosen zone', () => {
    expect(at('2026-12-08 17:30', 'Asia/Ho_Chi_Minh')).toEqual({ ok: true, ms: utcMs(2026, 12, 8, 10, 30), readAs: 'isoInZone' });
    expect(at('2026-12-08', 'Asia/Ho_Chi_Minh').ms).toBe(utcMs(2026, 12, 7, 17));
    expect(at('2026-01-15T12:00', 'America/New_York').ms).toBe(utcMs(2026, 1, 15, 17));
    expect(at('2026-07-01T12:00', 'America/New_York').ms).toBe(utcMs(2026, 7, 1, 16));
  });

  it('moves a time the clocks skip forward, and takes the first of a time that happens twice', () => {
    // 8 March 2026, 02:30 does not exist in New York: it is read as 03:30 EDT.
    expect(at('2026-03-08T02:30', 'America/New_York').ms).toBe(utcMs(2026, 3, 8, 7, 30));
    // 1 November 2026, 01:30 happens twice: the first (EDT, UTC−4).
    expect(at('2026-11-01T01:30', 'America/New_York').ms).toBe(utcMs(2026, 11, 1, 5, 30));
  });

  it('falls back to what Date reads (RFC 2822)', () => {
    expect(at('Tue, 08 Dec 2026 10:30:00 GMT')).toEqual({ ok: true, ms: utcMs(2026, 12, 8, 10, 30), readAs: 'text' });
  });

  it('says what is wrong', () => {
    expect(errorOf('2026-02-30')).toBe('badField');
    expect(errorOf('2026-13-01T00:00Z')).toBe('badField');
    expect(errorOf('2026-12-08T24:00')).toBe('badField');
    expect(errorOf('2026-12-08T10:00+25:00')).toBe('badField');
    expect(errorOf('not a date')).toBe('invalid');
    expect(parseMoment('   ', 'auto', 'UTC')).toBeNull();
  });
});

describe('time zone offsets', () => {
  it('knows fixed zones and summer time', () => {
    const winter = utcMs(2026, 1, 15, 12);
    const summer = utcMs(2026, 7, 15, 12);
    expect(zoneOffset(winter, 'UTC')).toBe(0);
    expect(zoneOffset(summer, 'Asia/Ho_Chi_Minh')).toBe(7 * H);
    expect(zoneOffset(winter, 'America/New_York')).toBe(-5 * H);
    expect(zoneOffset(summer, 'America/New_York')).toBe(-4 * H);
    // Around the change on 8 March 2026 at 07:00 UTC.
    expect(zoneOffset(utcMs(2026, 3, 8, 6, 59, 59), 'America/New_York')).toBe(-5 * H);
    expect(zoneOffset(utcMs(2026, 3, 8, 7), 'America/New_York')).toBe(-4 * H);
  });

  it('writes offsets', () => {
    expect(formatOffset(7 * H)).toBe('+07:00');
    expect(formatOffset(-4.5 * H)).toBe('-04:30');
    expect(formatOffset(0)).toBe('+00:00');
    expect(formatOffset(-(4 * H + 56 * 60_000 + 2000))).toBe('-04:56:02');
  });
});

describe('writing a moment', () => {
  const ms = utcMs(2026, 12, 8, 10, 30);

  it('in ISO 8601, UTC or with the zone’s offset', () => {
    expect(isoString(ms, 0, true)).toBe('2026-12-08T10:30:00Z');
    expect(isoString(ms, 7 * H)).toBe('2026-12-08T17:30:00+07:00');
    expect(isoString(ms, 0)).toBe('2026-12-08T10:30:00+00:00');
    expect(isoString(ms + 7, -5 * H)).toBe('2026-12-08T05:30:00.007-05:00');
    expect(isoString(utcMs(-1, 1, 1), 0, true)).toBe('-000001-01-01T00:00:00Z');
    expect(isoString(utcMs(12026, 1, 1), 0, true)).toBe('+012026-01-01T00:00:00Z');
  });

  it('as an HTTP date and Unix seconds', () => {
    expect(httpDate(ms)).toBe('Tue, 08 Dec 2026 10:30:00 GMT');
    expect(unixSeconds(ms + 999)).toBe(1_796_725_800);
    expect(unixSeconds(-1)).toBe(-1);
  });

  it('numbers its ISO week and its day of the year', () => {
    expect(isoWeekString({ year: 2026, month: 12, day: 8 })).toBe('2026-W50-2');
    expect(isoWeekString({ year: 2027, month: 1, day: 1 })).toBe('2026-W53-5');
    expect(isoWeekString({ year: 2024, month: 12, day: 30 })).toBe('2025-W01-1');
    expect(dayOfYear({ year: 2026, month: 12, day: 8 })).toBe(342);
    expect(dayOfYear({ year: 2024, month: 12, day: 31 })).toBe(366);
    expect(dayOfYear({ year: 2026, month: 1, day: 1 })).toBe(1);
  });

  it('says how far it is from now in the largest unit that fits', () => {
    const now = utcMs(2026, 12, 8, 12);
    expect(relativeParts(now, now)).toEqual({ value: 0, unit: 'second' });
    expect(relativeParts(now + 1_500, now)).toEqual({ value: 0, unit: 'second' });
    expect(relativeParts(now - 12_000, now)).toEqual({ value: -12, unit: 'second' });
    expect(relativeParts(now + 90_000, now)).toEqual({ value: 2, unit: 'minute' });
    expect(relativeParts(now - 3 * 86_400_000, now)).toEqual({ value: -3, unit: 'day' });
    expect(relativeParts(now - 15 * 86_400_000, now)).toEqual({ value: -2, unit: 'week' });
    expect(relativeParts(now + 400 * 86_400_000, now)).toEqual({ value: 1, unit: 'year' });
  });
});
