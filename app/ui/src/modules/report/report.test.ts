import { describe, expect, it } from 'vitest';
import type { Activity, ActivityEvent, TaskActivity } from '@/lib/api';
import { authorLabel, eventBy, eventText, groupByDay, summaryText, toMarkdown, updateSnippet } from './model';
import { dayCount, periodDays, shiftAnchor, toRange } from './range';

const none = { fromDay: '2026-01-01', toDay: '2026-01-01' };
const at = (day: string, h: number, m = 0) => {
  const [y, mo, d] = day.split('-').map(Number);
  return new Date(y, mo - 1, d, h, m).getTime();
};

describe('periods', () => {
  it('a week runs from Monday to Sunday', () => {
    expect(periodDays('week', '2026-12-04', none)).toEqual({ fromDay: '2026-11-30', toDay: '2026-12-06' }); // a Thursday
    expect(periodDays('week', '2026-12-06', none)).toEqual({ fromDay: '2026-11-30', toDay: '2026-12-06' }); // its Sunday
    expect(periodDays('week', '2026-12-07', none)).toEqual({ fromDay: '2026-12-07', toDay: '2026-12-13' }); // next Monday
  });

  it('a month runs from its first to its last day', () => {
    expect(periodDays('month', '2026-02-15', none)).toEqual({ fromDay: '2026-02-01', toDay: '2026-02-28' });
    expect(periodDays('month', '2028-02-03', none)).toEqual({ fromDay: '2028-02-01', toDay: '2028-02-29' });
    expect(periodDays('month', '2026-12-31', none)).toEqual({ fromDay: '2026-12-01', toDay: '2026-12-31' });
  });

  it('custom days come in order', () => {
    expect(periodDays('custom', 'x', { fromDay: '2026-12-09', toDay: '2026-12-02' })).toEqual({ fromDay: '2026-12-02', toDay: '2026-12-09' });
    expect(dayCount({ fromDay: '2026-12-02', toDay: '2026-12-09' })).toBe(8);
    expect(dayCount({ fromDay: '2026-01-01', toDay: '2026-12-31' })).toBe(365);
  });

  it('steps a whole period', () => {
    expect(shiftAnchor('day', '2026-12-01', -1)).toBe('2026-11-30');
    expect(shiftAnchor('week', '2026-12-04', 1)).toBe('2026-12-11');
    expect(shiftAnchor('month', '2026-01-31', 1)).toBe('2026-02-01');
    expect(shiftAnchor('month', '2026-01-15', -1)).toBe('2025-12-01');
  });

  it('covers whole local days, the last one included', () => {
    const r = toRange({ fromDay: '2026-12-04', toDay: '2026-12-05' });
    expect(r.from).toBe(at('2026-12-04', 0));
    expect(r.to).toBe(at('2026-12-06', 0));
  });
});

const task = (id: string, events: ActivityEvent[], extra: Partial<TaskActivity> = {}): TaskActivity => ({
  id,
  code: `GBI-0000${id}`,
  title: `Task ${id}`,
  columnName: 'Inprocess',
  columnColor: 'blue',
  columnDone: false,
  typeName: null,
  typeColor: null,
  deleted: false,
  events,
  ...extra,
});

const activity: Activity = {
  from: at('2026-12-04', 0),
  to: at('2026-12-06', 0),
  me: 'Thuong',
  authors: ['Thuong', 'Claude'],
  unattributedHidden: 0,
  summary: { tasks: 2, done: 1, created: 1, updates: 1, moves: 2 },
  boards: [
    {
      projectId: 'w1',
      name: 'GBI',
      code: 'GBI',
      tasks: [
        task('1', [
          { kind: 'created', at: at('2026-12-04', 7, 30), author: 'Claude' },
          { kind: 'moved', at: at('2026-12-04', 9), author: 'Thuong', from: 'Pending', to: 'Inprocess', done: false },
          { kind: 'update', at: at('2026-12-05', 10), author: 'Thuong', id: 'u1', text: '**Called** the client\n\nWaiting for the file' },
          { kind: 'moved', at: at('2026-12-05', 16), author: 'thuong', from: 'Inprocess', to: 'Done', done: true },
        ]),
        task('2', [{ kind: 'edited', at: at('2026-12-04', 11), fields: ['description', 'dueDate'], customFields: ['Points'] }]),
      ],
    },
  ],
};

describe('the report in words', () => {
  it('says the counts, leaving out the zeros', () => {
    expect(summaryText(activity.summary)).toBe('2 tasks · 1 done · 1 new · 1 update · 2 moves');
    expect(summaryText({ tasks: 1, done: 0, created: 0, updates: 0, moves: 0 })).toBe('1 task');
  });

  it('names the person themself "You" and says who else did something', () => {
    expect(authorLabel('thuong ', 'Thuong')).toBe('You');
    expect(authorLabel('', 'Thuong')).toBe('Unknown');
    expect(authorLabel('', '')).toBe('You');
    const [created, moved] = activity.boards[0].tasks[0].events;
    expect(eventBy(created, 'Thuong')).toBe('Claude');
    expect(eventBy(moved, 'Thuong')).toBeNull();
  });

  it('puts events in words', () => {
    const [t1, t2] = activity.boards[0].tasks;
    expect(eventText(t1.events[1])).toBe('Pending → Inprocess');
    expect(eventText(t1.events[2])).toBe('Called the client Waiting for the file');
    expect(eventText(t2.events[0])).toBe('Edited the description, the due date and Points');
    expect(updateSnippet('a'.repeat(300), 10)).toBe(`${'a'.repeat(9)}…`);
  });

  it('splits a longer period into days, oldest first', () => {
    const days = groupByDay(activity);
    expect(days.map((d) => d.day)).toEqual(['2026-12-04', '2026-12-05']);
    // The 4th: task 2's edit at 11:00 came after task 1's move at 9:00.
    expect(days[0].boards[0].tasks.map((t) => [t.id, t.events.length])).toEqual([
      ['2', 1],
      ['1', 2],
    ]);
    expect(days[1].boards[0].tasks.map((t) => [t.id, t.events.length])).toEqual([['1', 2]]);
  });

  it('copies as Markdown', () => {
    const md = toMarkdown(activity, '4 – 5 Dec 2026', { multiDay: true, byDay: false });
    expect(md).toContain('# Report: 4 – 5 Dec 2026');
    expect(md).toContain('## GBI (GBI)');
    expect(md).toContain('- **GBI-00001 Task 1** · Inprocess');
    expect(md).toMatch(/ {2}- .+ Created \(by Claude\)\n/);
    expect(md).toMatch(/ {2}- .+ Update: Called the client Waiting for the file\n/);
    expect(md).toMatch(/Inprocess → Done · finished\n/);
    const byDay = toMarkdown(activity, 'x', { multiDay: true, byDay: true });
    expect(byDay.match(/^## /gm)).toHaveLength(2);
    expect(byDay).toContain('### GBI (GBI)');
  });
});
