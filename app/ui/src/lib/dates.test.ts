import { describe, expect, it } from 'vitest';
import { formatDay, formatDayLong, fromLocalInput, parseDay, toLocalInput } from './dates';

describe('calendar days', () => {
  it('parses YYYY-MM-DD as that local day, and rejects what is not a real day', () => {
    const d = parseDay('2026-12-05')!;
    expect([d.getFullYear(), d.getMonth(), d.getDate(), d.getHours()]).toEqual([2026, 11, 5, 0]);
    expect(parseDay('2024-02-29')).not.toBeNull();
    expect(parseDay('2026-02-29')).toBeNull();
    expect(parseDay('2026-13-01')).toBeNull();
    expect(parseDay('12/05/2026')).toBeNull();
    expect(parseDay('')).toBeNull();
  });

  it('formats short (no year in the current year) and long', () => {
    const now = new Date(2026, 11, 3);
    expect(formatDay('2026-12-12', now)).not.toContain('2026');
    expect(formatDay('2026-12-12', now)).toContain('12');
    expect(formatDay('2027-01-05', now)).toContain('2027');
    expect(formatDayLong('2026-12-12')).toContain('2026');
    // Never shifted by the time zone (no UTC parsing).
    expect(formatDayLong('2026-12-01')).toContain('1');
    expect(formatDayLong('2026-12-01')).not.toContain('30');
  });
});

describe('datetime-local values', () => {
  it('round-trips a moment to the minute, in local time', () => {
    const ms = new Date(2026, 11, 3, 14, 30).getTime();
    expect(toLocalInput(ms)).toBe('2026-12-03T14:30');
    expect(fromLocalInput('2026-12-03T14:30')).toBe(ms);
    expect(toLocalInput(new Date(2026, 0, 2, 3, 4, 59).getTime())).toBe('2026-01-02T03:04');
  });

  it('gives null for an empty or malformed value', () => {
    expect(fromLocalInput('')).toBeNull();
    expect(fromLocalInput('tomorrow')).toBeNull();
  });
});
