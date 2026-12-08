import { useEffect, useRef, useState } from 'react';
import type { ActivityEvent, BoardActivity, TaskActivity } from '@/lib/api';
import { cn } from '@/lib/cn';
import { sketchRadius } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { useNotifications } from '@/notifications/store';
import { Button } from '@/components/ui/Button';
import { TextInput } from '@/components/ui/Field';
import { StatusDot, TypeBadge } from '@/components/ui/Marks';
import { AiMark } from '@/components/ui/AiMark';
import { ViewTab } from '@/components/ui/ViewTab';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { authorLabel, boardHeading, eventBy, eventText, groupByDay, nameKey, summaryText, toMarkdown } from './model';
import {
  dayOfMoment,
  formatDays,
  formatMonth,
  formatShortDay,
  formatTime,
  formatWeekdayDay,
  MAX_DAYS,
  PERIODS,
  shiftAnchor,
  today,
  type DayRange,
  type Period,
} from './range';
import { daysOf, rangeProblem, useReport } from './store';

const EVENT_ICON: Record<ActivityEvent['kind'], IconName> = {
  created: 'plus',
  moved: 'arrowRight',
  update: 'note',
  edited: 'pencil',
  trashed: 'trash',
  restored: 'restore',
};

/** The period in words: "Today, Thursday, 4 Dec 2026", "This week, 1 – 7 Dec 2026", "December 2026"… */
function periodLabel(period: Period, anchor: string, days: DayRange): string {
  const now = today();
  switch (period) {
    case 'day':
      if (anchor === now) return S.report.todayLabel(formatWeekdayDay(anchor));
      if (anchor === shiftAnchor('day', now, -1)) return S.report.yesterdayLabel(formatWeekdayDay(anchor));
      return formatWeekdayDay(anchor);
    case 'week':
      return days.fromDay <= now && now <= days.toDay ? S.report.thisWeek(formatDays(days)) : formatDays(days);
    case 'month':
      return formatMonth(anchor);
    case 'custom':
      return formatDays(days);
  }
}

/** One thing that happened to a task: when, what, and who when it was someone else (with an AI app's mark, D129). */
function EventLine({ event, me, withDay }: { event: ActivityEvent; me: string; withDay: boolean }) {
  const by = eventBy(event, me);
  return (
    <li className="flex items-start gap-3">
      <span className={cn('wd-text-pencil-note shrink-0 whitespace-nowrap text-ink-muted', withDay ? 'min-w-32' : 'min-w-16')}>
        {withDay ? `${formatShortDay(dayOfMoment(event.at))} ${formatTime(event.at)}` : formatTime(event.at)}
      </span>
      <Icon name={EVENT_ICON[event.kind]} className="mt-half size-4 shrink-0 text-ink-muted" />
      <span className={cn('wd-text-body min-w-0 flex-1 break-words', event.kind === 'update' ? 'text-ink' : 'text-ink-muted')}>
        {eventText(event)}
        {event.kind === 'moved' && event.done && (
          <span className="ml-2 inline-flex items-center gap-1 text-ink">
            <Icon name="check" className="size-4" />
            {S.report.finished}
          </span>
        )}
        {by && (
          <span className="wd-text-caption ml-2 text-ink-muted">
            {S.report.by(by)}
            <AiMark name={by} className="ml-1 inline align-middle" />
          </span>
        )}
      </span>
    </li>
  );
}

/** A task and what happened to it; the title opens it on its board (not from the trash). */
function TaskCard({ task, board, me, withDay }: { task: TaskActivity; board: BoardActivity; me: string; withDay: boolean }) {
  const openTask = useNotifications((s) => s.openTask);
  return (
    <li className={cn('sketchy bg-surface p-3', sketchRadius(task.id))}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <button
          type="button"
          disabled={task.deleted}
          aria-label={S.report.openTask(task.title)}
          onClick={() => void openTask(board.projectId, task.id)}
          className={cn('min-w-0 flex-1 text-left', !task.deleted && 'hover:underline')}
        >
          <span className="wd-text-card-title block truncate text-ink">
            {task.code && <span className="wd-text-pencil-note mr-2 text-ink-muted">{task.code}</span>}
            {task.title}
          </span>
        </button>
        {task.typeName && task.typeColor && <TypeBadge name={task.typeName} color={task.typeColor} />}
        <span className="wd-text-caption flex shrink-0 items-center gap-1 text-ink-muted">
          <StatusDot color={task.columnColor} />
          {task.deleted ? S.report.inTrash : task.columnName}
        </span>
      </div>
      <ol className="mt-2 flex flex-col gap-1 border-t-thin border-dashed border-ink-faint pt-2">
        {task.events.map((e, i) => (
          <EventLine key={`${e.kind}-${e.at}-${i}`} event={e} me={me} withDay={withDay} />
        ))}
      </ol>
    </li>
  );
}

function BoardSection({ board, me, withDay, small }: { board: BoardActivity; me: string; withDay: boolean; small?: boolean }) {
  return (
    <section className="flex flex-col gap-2">
      <h3 className={cn(small ? 'wd-text-label text-ink-muted' : 'wd-text-section-title text-ink')}>{boardHeading(board)}</h3>
      <ul className="flex flex-col gap-3">
        {board.tasks.map((t) => (
          <TaskCard key={t.id} task={t} board={board} me={me} withDay={withDay} />
        ))}
      </ul>
    </section>
  );
}

/** Custom period: the first and last day (a native date field each). */
function CustomDays({ custom, onChange }: { custom: DayRange; onChange: (days: DayRange) => void }) {
  const day = /^\d{4}-\d{2}-\d{2}$/;
  return (
    <div className="flex flex-wrap items-center gap-3">
      <label className="wd-text-caption flex items-center gap-2 text-ink-muted">
        {S.report.from}
        <TextInput
          type="date"
          className="w-40"
          value={custom.fromDay}
          onChange={(e) => day.test(e.target.value) && onChange({ ...custom, fromDay: e.target.value })}
        />
      </label>
      <label className="wd-text-caption flex items-center gap-2 text-ink-muted">
        {S.report.to}
        <TextInput
          type="date"
          className="w-40"
          value={custom.toDay}
          onChange={(e) => day.test(e.target.value) && onChange({ ...custom, toDay: e.target.value })}
        />
      </label>
    </div>
  );
}

/**
 * "What did I do today?": the tasks something happened to in a day, a week, a month or the days picked, on every
 * board, with what happened and when (DECISIONS D125). Copies as Markdown for a daily or weekly report.
 */
export function ReportModule() {
  const period = useReport((s) => s.period);
  const anchor = useReport((s) => s.anchor);
  const custom = useReport((s) => s.custom);
  const author = useReport((s) => s.author);
  const groupBy = useReport((s) => s.groupBy);
  const status = useReport((s) => s.status);
  const error = useReport((s) => s.error);
  const data = useReport((s) => s.data);
  const shown = useReport((s) => s.shown);
  const load = useReport((s) => s.load);
  const setPeriod = useReport((s) => s.setPeriod);
  const step = useReport((s) => s.step);
  const goToday = useReport((s) => s.goToday);
  const setCustom = useReport((s) => s.setCustom);
  const setAuthor = useReport((s) => s.setAuthor);
  const setGroupBy = useReport((s) => s.setGroupBy);
  const [copied, setCopied] = useState(false);

  // The app's own writes send no data-changed event: read again every time the view opens, and after a profile
  // switch emptied the store while it is open.
  const opened = useRef(false);
  useEffect(() => {
    if (opened.current && status !== 'idle') return;
    opened.current = true;
    void load();
  }, [status, load]);

  const days = daysOf({ period, anchor, custom });
  const problem = rangeProblem(days);
  const label = periodLabel(period, anchor, days);
  const now = today();
  const holdsToday = days.fromDay <= now && now <= days.toDay;
  const multiDay = shown ? shown.fromDay !== shown.toDay : days.fromDay !== days.toDay;
  const byDay = multiDay && groupBy === 'day';
  const empty = !data || data.boards.length === 0;

  const copy = async () => {
    if (!data) return;
    try {
      await navigator.clipboard.writeText(toMarkdown(data, label, { multiDay, byDay }));
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      toast({ title: S.common.copyFailed, description: S.common.copyFailedDetail, variant: 'error' });
    }
  };

  const authors = data ? [...data.authors] : [];
  if (author !== null && !authors.some((a) => a === author)) authors.push(author);

  let body;
  if (problem && !data) body = null;
  else if (status === 'idle' || (status === 'loading' && !data)) body = <LoadingState title={S.report.loadingTitle} className="pt-24" />;
  else if (status === 'error') body = <ErrorState title={S.report.errorTitle} error={error} onRetry={() => void load()} className="pt-24" />;
  else if (empty)
    body = (
      <StateMessage
        picture="notebook"
        title={author !== null && data ? S.report.emptyByTitle(authorLabel(author, data.me)) : S.report.emptyTitle}
        detail={S.report.emptyDetail}
        className="pt-16"
      />
    );
  else if (byDay)
    body = groupByDay(data).map((g) => (
      <section key={g.day} className="flex flex-col gap-3">
        <h2 className="wd-text-section-title text-ink">{formatWeekdayDay(g.day)}</h2>
        {g.boards.map((b) => (
          <BoardSection key={b.projectId} board={b} me={data.me} withDay={false} small />
        ))}
      </section>
    ));
  else
    body = data.boards.map((b) => <BoardSection key={b.projectId} board={b} me={data.me} withDay={multiDay} />);

  return (
    <div className="flex h-full flex-col">
      <header className="flex min-h-16 flex-wrap items-center gap-x-5 gap-y-3 px-4 pb-3 pt-4">
        <h1 className="wd-text-module-title text-ink">{S.report.title}</h1>
        <div role="group" aria-label={S.report.periods} className="flex items-center gap-1">
          {PERIODS.map((p) => (
            <ViewTab key={p} active={period === p} onClick={() => setPeriod(p)}>
              {S.report[p]}
            </ViewTab>
          ))}
        </div>
        {period === 'custom' ? (
          <CustomDays custom={custom} onChange={setCustom} />
        ) : (
          <div className="flex min-w-0 items-center gap-1">
            <Button variant="quiet" aria-label={S.report.previous} title={S.report.previous} onClick={() => step(-1)}>
              <Icon name="chevron" className="size-4 rotate-90" />
            </Button>
            <span className="wd-text-label min-w-0 truncate text-ink" aria-live="polite">
              {label}
            </span>
            <Button variant="quiet" aria-label={S.report.next} title={S.report.next} onClick={() => step(1)}>
              <Icon name="chevron" className="size-4 -rotate-90" />
            </Button>
            {!holdsToday && (
              <Button size="sm" className="ml-2" onClick={goToday}>
                {S.report.today}
              </Button>
            )}
          </div>
        )}
        <Button className="ml-auto" title={S.report.copyHint} disabled={status !== 'ready' || empty} onClick={() => void copy()}>
          <Icon name={copied ? 'check' : 'copy'} className="size-4" />
          {copied ? S.common.copied : S.report.copy}
        </Button>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto px-4 pb-8">
        <div className="mx-auto flex max-w-prose flex-col gap-5">
          {problem && (
            <p role="alert" className="wd-text-caption text-danger">
              {S.report.tooLong(MAX_DAYS)}
            </p>
          )}
          {data && status !== 'error' && (
            <div className="flex flex-col gap-2">
              <p className="wd-text-label text-ink" aria-label={S.report.summary}>
                {summaryText(data.summary)}
              </p>
              <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
                {authors.length > 1 || author !== null ? (
                  <div role="group" aria-label={S.report.authors} className="flex flex-wrap items-center gap-1">
                    <ViewTab active={author === null} onClick={() => setAuthor(null)}>
                      {S.report.everyone}
                    </ViewTab>
                    {authors.map((a) => (
                      <ViewTab key={a} active={author === a} onClick={() => setAuthor(a)}>
                        {nameKey(a) !== nameKey(data.me) && <AiMark name={a} plain={author === a} className="mr-1 inline align-middle" />}
                        {authorLabel(a, data.me)}
                      </ViewTab>
                    ))}
                  </div>
                ) : null}
                {multiDay && (
                  <div role="group" aria-label={S.report.groupBy} className="flex items-center gap-1">
                    <ViewTab active={groupBy === 'task'} onClick={() => setGroupBy('task')}>
                      {S.report.byTask}
                    </ViewTab>
                    <ViewTab active={groupBy === 'day'} onClick={() => setGroupBy('day')}>
                      {S.report.byDay}
                    </ViewTab>
                  </div>
                )}
              </div>
              {data.unattributedHidden > 0 && <p className="wd-text-caption text-ink-muted">{S.report.hiddenEdits(data.unattributedHidden)}</p>}
            </div>
          )}
          {body}
        </div>
      </div>
    </div>
  );
}
