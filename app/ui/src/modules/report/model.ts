// What the Report view and its Markdown copy say about an `Activity` (`report_activity`, docs/ipc.md → Report): the
// summary counts, the events in words, the days of a longer period, and the report as Markdown.
import type { Activity, ActivityEvent, ActivitySummary, BoardActivity, TaskActivity } from '@/lib/api';
import { S } from '@/lib/strings';
import { stripMarkdown } from '@/modules/notes/text';
import { dayOfMoment, formatShortDay, formatTime } from './range';

/** The summary in words; counts of 0 are left out (the number of tasks always shows). */
export function summaryText(s: ActivitySummary): string {
  const parts = [S.report.tasks(s.tasks)];
  if (s.done) parts.push(S.report.done(s.done));
  if (s.created) parts.push(S.report.created(s.created));
  if (s.updates) parts.push(S.report.updates(s.updates));
  if (s.moves) parts.push(S.report.moves(s.moves));
  return parts.join(' · ');
}

/** How core compares names: trimmed, inner spaces collapsed, lower case. */
export const nameKey = (name: string) => name.split(/\s+/).filter(Boolean).join(' ').toLowerCase();

/** An author as the view names them: "You" for the person's own work, "Unknown" for none. */
export function authorLabel(name: string, me: string): string {
  if (nameKey(name) === nameKey(me)) return S.report.you;
  return name.trim() ? name : S.report.unknownAuthor;
}

/** Who did it, when it is worth saying: someone else than the person (nothing for their own work or no author). */
export function eventBy(e: ActivityEvent, me: string): string | null {
  if (!('author' in e) || !e.author.trim() || nameKey(e.author) === nameKey(me)) return null;
  return e.author;
}

/** An update's text on one line: Markdown taken out, at most `max` characters. */
export function updateSnippet(text: string, max = 280): string {
  const plain = stripMarkdown(text).replace(/\s+/g, ' ').trim();
  return plain.length > max ? `${plain.slice(0, max - 1).trimEnd()}…` : plain;
}

/** What happened, in words (without who and when). */
export function eventText(e: ActivityEvent): string {
  switch (e.kind) {
    case 'created':
      return S.report.createdEvent;
    case 'moved':
      return S.report.moved(e.from, e.to);
    case 'update':
      return updateSnippet(e.text);
    case 'edited':
      return S.report.edited([...e.fields.map((f) => S.report.fields[f]), ...e.customFields]);
    case 'trashed':
      return S.report.trashed;
    case 'restored':
      return S.report.restored;
  }
}

/** One day of a longer period: the boards and tasks something happened to that day, with that day's events only. */
export interface DayGroup {
  /** "YYYY-MM-DD", local. */
  day: string;
  boards: BoardActivity[];
}

/** The days of `a` with something in them, oldest first; boards in their usual order, tasks latest first. */
export function groupByDay(a: Activity): DayGroup[] {
  const days = new Map<string, Map<string, BoardActivity>>();
  for (const b of a.boards) {
    for (const t of b.tasks) {
      const byDay = new Map<string, ActivityEvent[]>();
      for (const e of t.events) {
        const day = dayOfMoment(e.at);
        byDay.set(day, [...(byDay.get(day) ?? []), e]);
      }
      for (const [day, events] of byDay) {
        const boards = days.get(day) ?? new Map<string, BoardActivity>();
        days.set(day, boards);
        const board = boards.get(b.projectId) ?? { ...b, tasks: [] };
        boards.set(b.projectId, board);
        board.tasks.push({ ...t, events });
      }
    }
  }
  const order = a.boards.map((b) => b.projectId);
  const last = (t: TaskActivity) => t.events[t.events.length - 1]?.at ?? 0;
  return [...days.entries()]
    .sort(([x], [y]) => (x < y ? -1 : x > y ? 1 : 0))
    .map(([day, boards]) => ({
      day,
      boards: [...boards.values()]
        .sort((x, y) => order.indexOf(x.projectId) - order.indexOf(y.projectId))
        .map((b) => ({ ...b, tasks: [...b.tasks].sort((x, y) => last(y) - last(x)) })),
    }));
}

/** A board's heading: its name, with its code. */
export const boardHeading = (b: BoardActivity) => (b.code ? `${b.name} (${b.code})` : b.name);

/** A task's line: its code and title. */
export const taskHeading = (t: TaskActivity) => (t.code ? `${t.code} ${t.title}` : t.title);

function markdownTasks(tasks: TaskActivity[], me: string, withDay: boolean): string[] {
  const lines: string[] = [];
  for (const t of tasks) {
    const state = [t.columnName, t.deleted ? S.report.inTrash : ''].filter(Boolean).join(' · ');
    lines.push(`- **${taskHeading(t)}**${state ? ` · ${state}` : ''}`);
    for (const e of t.events) {
      const when = withDay ? `${formatShortDay(dayOfMoment(e.at))} ${formatTime(e.at)}` : formatTime(e.at);
      const what = e.kind === 'update' ? S.report.markdownUpdate(eventText(e)) : eventText(e);
      const by = eventBy(e, me);
      const finished = e.kind === 'moved' && e.done ? ` · ${S.report.finished}` : '';
      lines.push(`  - ${when} ${what}${finished}${by ? ` (${S.report.by(by)})` : ''}`);
    }
  }
  return lines;
}

/**
 * The report as Markdown, to paste into a chat or an email: a title, the summary, then the boards (or, `byDay`, the
 * days and their boards) with each task's events. A period of several days dates each event (by task) or each day.
 */
export function toMarkdown(a: Activity, periodLabel: string, opts: { multiDay: boolean; byDay: boolean }): string {
  const out = [`# ${S.report.markdownTitle(periodLabel)}`, '', summaryText(a.summary)];
  if (opts.multiDay && opts.byDay) {
    for (const g of groupByDay(a)) {
      out.push('', `## ${formatShortDay(g.day)}`);
      for (const b of g.boards) out.push('', `### ${boardHeading(b)}`, '', ...markdownTasks(b.tasks, a.me, false));
    }
  } else {
    for (const b of a.boards) out.push('', `## ${boardHeading(b)}`, '', ...markdownTasks(b.tasks, a.me, opts.multiDay));
  }
  return `${out.join('\n')}\n`;
}
