import { useDeferredValue, useEffect, useId, useMemo, useState, type ReactNode } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { useNow } from '@/lib/syncStatus';
import { TextInput } from '@/components/ui/Field';
import { clamp, NumberOption, OptionBar, Panes, SelectOption } from '../components/Options';
import { CopyButton, PaneButton } from '../components/TextPane';
import { useToolState } from '../store';
import { formatOffset, isoString, isValidZone, localZone, NOW_WITHIN, relativeParts, timeZones, zoneOffset } from '../date/logic';
import {
  DAY_NAMES,
  describeCron,
  describeField,
  MACROS,
  MONTH_NAMES,
  nextRuns,
  parseCron,
  uses24Hours,
  type CronError,
  type Field,
  type FieldId,
} from './logic';

/** `zone` empty: the computer's own zone, as in the Date tool. */
const DEFAULTS = { input: '', zone: '', count: 10 };
const PERSIST = ['zone', 'count'] as const;
const MAX_RUNS = 50;
const MAX_TIMEOUT = 2 ** 31 - 1;

const EXAMPLES = [
  '*/5 * * * *',
  '0 * * * *',
  '0 9 * * 1-5',
  '30 18 * * FRI',
  '0 0 1 * *',
  '0 0 L * *',
  '0 8 * * MON#1',
  '0 */6 * * *',
  '0 0 1 1 *',
  '*/30 * * * * *',
  '@daily',
];

const HEAD = 'wd-text-label sticky top-0 whitespace-nowrap border-b-thin border-ink-muted bg-surface px-3 py-1h text-left font-normal text-ink-muted';
const cell = (last: boolean) => cn('px-3 py-1 align-top', !last && 'border-b-thin border-ink-faint');

/** The error in words, naming the field at fault and how to put it right. */
function cronErrorText(e: CronError): string {
  const t = S.tool.cron;
  const x = t.errors;
  const name = (field: FieldId) => t.fields[field].name;
  switch (e.code) {
    case 'tooFew':
      return x.tooFew(e.count);
    case 'tooMany':
      return x.tooMany(e.count);
    case 'yearField':
      return x.yearField;
    case 'unknownMacro':
      return x.unknownMacro(e.macro);
    case 'macroAlone':
      return x.macroAlone(e.macro);
    case 'reboot':
      return x.reboot;
    case 'emptyItem':
      return x.emptyItem(name(e.field));
    case 'outOfRange':
      return x.outOfRange(name(e.field), e.value, t.fields[e.field].range);
    case 'badValue':
      return x.badValue(name(e.field), e.token, t.fields[e.field].range);
    case 'badName':
      return x.badName(name(e.field), e.token, (e.field === 'month' ? MONTH_NAMES : DAY_NAMES).join(', '));
    case 'backwards':
      return x.backwards(name(e.field), e.range, e.split);
    case 'badStep':
      return x.badStep(name(e.field), e.token);
    case 'questionMark':
      return x.questionMark(name(e.field));
    case 'badL':
      return e.field === 'dayOfMonth' ? x.badLDay : e.field === 'dayOfWeek' ? x.badLWeekday : x.badL(name(e.field));
    case 'badHash':
      return e.field === 'dayOfWeek' ? x.badHash : x.hashElsewhere(name(e.field));
    case 'unsupported':
      return e.char === 'W' ? x.unsupportedW : x.unsupportedH(name(e.field));
    case 'never':
      return x.never;
    case 'failed':
      return x.failed(e.message);
  }
}

/** A section's heading row: its name, a note, and buttons on the right. */
function Heading({ id, label, note, children }: { id: string; label: string; note?: string; children?: ReactNode }) {
  return (
    <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
      <h3 id={id} className="field-label mb-0">
        {label}
      </h3>
      {note && <span className="wd-text-pencil-note text-ink-muted">{note}</span>}
      {children && <div className="ml-auto flex items-center">{children}</div>}
    </div>
  );
}

/** Each field: as typed, what it means, what it takes. */
function Breakdown({ fields, eitherDay, words }: { fields: Field[]; eitherDay: boolean; words: string }) {
  const t = S.tool.cron;
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex min-w-0 flex-col">
      <Heading id={id} label={t.breakdown} />
      <div className="overflow-auto rounded-swash border border-field-line bg-surface">
        <table className="wd-text-body w-full border-separate border-spacing-0 text-ink">
          <thead>
            <tr>
              {[t.field, t.value, t.meaning, t.allowed].map((h) => (
                <th key={h} scope="col" className={HEAD}>
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {fields.map((f, i) => {
              const last = i === fields.length - 1;
              return (
                <tr key={f.id}>
                  <th scope="row" className={cn(cell(last), 'whitespace-nowrap text-left font-normal text-ink-muted')}>
                    {t.fields[f.id].name}
                  </th>
                  <td className={cn(cell(last), 'wd-text-code break-all')}>{f.text}</td>
                  <td className={cell(last)}>{describeField(f, t, words)}</td>
                  <td className={cn(cell(last), 'whitespace-nowrap text-ink-muted')}>{t.fields[f.id].allowed}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {eitherDay && <p className="wd-text-caption mt-1 text-ink-muted">{t.eitherDay}</p>}
    </section>
  );
}

/** The next runs: the date as people read it, ISO 8601 in the zone, and how far off. */
function Runs({ runs, zone, seconds, now, words }: { runs: number[]; zone: string; seconds: boolean; now: number; words: string }) {
  const t = S.tool.cron;
  const id = useId();
  const rows = useMemo(() => {
    const date = new Intl.DateTimeFormat(dateLocale(), { dateStyle: 'full', timeStyle: seconds ? 'medium' : 'short', timeZone: zone });
    const relative = new Intl.RelativeTimeFormat(words, { numeric: 'auto' });
    return runs.map((ms) => {
      const away = relativeParts(ms, now);
      return { ms, when: date.format(ms), iso: isoString(ms, zoneOffset(ms, zone)), away: relative.format(away.value, away.unit) };
    });
  }, [runs, zone, seconds, now, words]);
  const note = `${zone} · UTC${formatOffset(zoneOffset(runs[0] ?? now, zone))}`;
  return (
    <section aria-labelledby={id} className="flex min-w-0 flex-col">
      <Heading id={id} label={t.runs} note={note}>
        <CopyButton text={rows.map((r) => r.iso).join('\n')} />
      </Heading>
      <div className="overflow-auto rounded-swash border border-field-line bg-surface">
        <table className="wd-text-body w-full border-separate border-spacing-0 text-ink">
          <thead>
            <tr>
              {[t.number, t.when, t.iso, t.fromNow].map((h) => (
                <th key={h} scope="col" className={HEAD}>
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((r, i) => {
              const last = i === rows.length - 1;
              return (
                <tr key={r.ms}>
                  <td className={cn(cell(last), 'tabular-nums text-ink-muted')}>{i + 1}</td>
                  <td className={cell(last)}>{r.when}</td>
                  <td className={cn(cell(last), 'wd-text-code whitespace-nowrap')}>{r.iso}</td>
                  <td className={cn(cell(last), 'whitespace-nowrap text-ink-muted')}>{r.away}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}

/** Cron Parser: a cron expression in words, field by field, and its next runs in a time zone. */
export default function CronTool() {
  const t = S.tool.cron;
  const id = useId();
  const wordsId = useId();
  const [state, patch] = useToolState('cron', DEFAULTS, PERSIST);
  const input = useDeferredValue(state.input);
  // Words (the schedule, names of months and days, "in 3 hours") follow the UI language, as in the Date tool.
  const words = dateLocale() ?? 'en';
  const local = useMemo(() => localZone(), []);
  const zone = state.zone && isValidZone(state.zone) ? state.zone : local;
  const zoneOptions = useMemo(() => {
    const zones = timeZones();
    // A zone chosen on a system that listed it stays offered here (lists differ between versions).
    if (zone !== local && !zones.includes(zone)) zones.push(zone);
    return [{ value: '', label: t.localZone(local) }, ...zones.map((z) => ({ value: z, label: z }))];
  }, [local, zone, t]);
  const count = clamp(state.count, 1, MAX_RUNS);

  const parsed = useMemo(() => parseCron(input), [input]);
  const schedule = parsed?.ok ? parsed.schedule : null;
  const expression = schedule?.expression ?? null;
  // The clock (12 or 24 hours) follows the regional format, as the dates do.
  const hours24 = uses24Hours(dateLocale());
  const description = useMemo(() => (expression ? describeCron(expression, words, hours24) : null), [expression, words, hours24]);

  // The runs count from `from`: set when something is typed or chosen, and again once the first run has passed.
  const [from, setFrom] = useState(() => Date.now());
  const change = (p: Partial<typeof DEFAULTS>) => {
    patch(p);
    setFrom(Date.now());
  };
  const runs = useMemo(() => (expression ? nextRuns(expression, zone, from, count) : null), [expression, zone, from, count]);
  const first = runs?.ok ? runs.runs[0] : undefined;
  useEffect(() => {
    if (first === undefined) return;
    // A timer waits about 24.8 days at most: a run further off is waited for in steps (`from` moves each time).
    const timer = setTimeout(() => setFrom(Date.now()), Math.min(Math.max(0, first - Date.now()) + 50, MAX_TIMEOUT));
    return () => clearTimeout(timer);
  }, [first, from]);
  // "In 3 hours" stays true while the tool is open.
  const now = useNow(NOW_WITHIN);

  const examples = useMemo(
    () => [
      { value: '', label: t.pickExample },
      ...EXAMPLES.map((e) => {
        const read = parseCron(e);
        const said = read?.ok ? describeCron(read.schedule.expression, words, hours24) : null;
        return { value: e, label: said ? `${e}  ·  ${said}` : e };
      }),
    ],
    [t, words, hours24],
  );
  const typed = state.input.trim().replace(/\s+/g, ' ');

  let error: string | undefined;
  let hint = t.hint;
  if (parsed && !parsed.ok) error = cronErrorText(parsed.error);
  else if (schedule) hint = schedule.macro ? t.macro(schedule.macro, MACROS[schedule.macro]) : schedule.seconds ? t.sixFields : t.fiveFields;

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <SelectOption
          label={t.examples}
          value={EXAMPLES.includes(typed) ? typed : ''}
          options={examples}
          onChange={(e) => e && change({ input: e })}
          className="w-72"
        />
        <SelectOption label={t.zone} value={zone === state.zone ? zone : ''} options={zoneOptions} onChange={(z) => change({ zone: z })} className="w-64" />
        <NumberOption label={t.count} value={state.count} min={1} max={MAX_RUNS} onChange={(n) => change({ count: n })} />
      </OptionBar>
      <div className="flex max-w-prose flex-col">
        <label htmlFor={id} className="field-label">
          {t.expression}
        </label>
        <div className="flex items-center gap-3">
          <TextInput
            id={id}
            value={state.input}
            onChange={(e) => change({ input: e.target.value })}
            placeholder={t.placeholder}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            aria-invalid={error ? true : undefined}
            aria-describedby={`${id}-note`}
            className="min-w-0 flex-1 font-mono"
          />
          <PaneButton disabled={!state.input} onClick={() => patch({ input: '' })}>
            {S.tools.clear}
          </PaneButton>
        </div>
        {error ? (
          <p id={`${id}-note`} role="alert" className="wd-text-caption mt-1 text-danger">
            {error}
          </p>
        ) : (
          <p id={`${id}-note`} className="wd-text-caption mt-1 text-ink-muted">
            {hint}
          </p>
        )}
      </div>
      {schedule && (
        <>
          {description && (
            <section aria-labelledby={wordsId} className="flex max-w-prose flex-col">
              <Heading id={wordsId} label={t.inWords}>
                <CopyButton text={description} />
              </Heading>
              <p className="wd-text-prose text-ink">{description}</p>
            </section>
          )}
          <Panes>
            <Breakdown fields={schedule.fields} eitherDay={schedule.eitherDay} words={words} />
            {runs?.ok ? (
              <Runs runs={runs.runs} zone={zone} seconds={schedule.seconds} now={now} words={words} />
            ) : (
              runs && (
                <section className="flex min-w-0 flex-col">
                  <Heading id={`${id}-runs`} label={t.runs} />
                  <p role="alert" className="wd-text-body text-danger">
                    {cronErrorText(runs.error)}
                  </p>
                </section>
              )
            )}
          </Panes>
        </>
      )}
    </div>
  );
}
