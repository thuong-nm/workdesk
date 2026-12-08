import { useDeferredValue, useId, useMemo } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { useNow } from '@/lib/syncStatus';
import { Button } from '@/components/ui/Button';
import { TextInput } from '@/components/ui/Field';
import { Choice, OptionBar, SelectOption } from '../components/Options';
import { PaneButton } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { ResultList, type ResultRow } from '../components/ResultList';
import {
  civilDate,
  dayOfYear,
  daysInYear,
  formatOffset,
  httpDate,
  isoString,
  isoWeek,
  isoWeekString,
  isValidZone,
  localZone,
  parseMoment,
  NOW_WITHIN,
  relativeParts,
  timeZones,
  unixSeconds,
  zoneOffset,
  type Unit,
} from './logic';

/** `zone` empty: the computer's own zone, whatever it is the day the tool opens. */
const DEFAULTS = { input: '', unit: 'auto' as Unit, zone: '' };
const PERSIST = ['unit', 'zone'] as const;
const UNITS: readonly Unit[] = ['auto', 's', 'ms'];
const CHOICES: ToolChoices<typeof DEFAULTS> = { unit: UNITS };

/** The moment written every way the tool knows, in `zone`. */
function resultRows(t: typeof S.tool.date, ms: number, zone: string, now: number): ResultRow[] {
  const offset = zoneOffset(ms, zone);
  const date = new Date(ms);
  const day = civilDate(ms, offset);
  // Words (weekday, "3 days ago") follow the UI language; the full date follows dateLocale() like the rest of the app.
  const words = dateLocale() ?? 'en';
  const relative = relativeParts(ms, now);
  return [
    { label: t.unixSeconds, value: String(unixSeconds(ms)) },
    { label: t.unixMs, value: String(ms) },
    { label: t.isoUtc, value: isoString(ms, 0, true) },
    { label: t.isoZone, value: isoString(ms, offset) },
    { label: t.local, value: new Intl.DateTimeFormat(dateLocale(), { dateStyle: 'full', timeStyle: 'long', timeZone: zone }).format(date) },
    { label: t.rfc, value: httpDate(ms) },
    { label: t.weekday, value: new Intl.DateTimeFormat(words, { weekday: 'long', timeZone: zone }).format(date) },
    { label: t.isoWeek, value: isoWeekString(day), note: t.weekNote(isoWeek(day).week) },
    { label: t.dayOfYear, value: String(dayOfYear(day)), note: t.ofDays(daysInYear(day.year)) },
    { label: t.relative, value: new Intl.RelativeTimeFormat(words, { numeric: 'auto' }).format(relative.value, relative.unit) },
  ];
}

/** Date: a timestamp or a written date, shown as Unix time, ISO 8601, RFC 2822 and the time in a chosen zone. */
export default function DateTool() {
  const t = S.tool.date;
  const id = useId();
  const [state, patch] = useToolState('date', DEFAULTS, PERSIST, CHOICES);
  const input = useDeferredValue(state.input);
  // A remembered unit counts only while it is still one.
  const unit = state.unit;
  // "3 minutes ago" stays true while the tool is open.
  const now = useNow(NOW_WITHIN);
  const local = useMemo(() => localZone(), []);
  const zone = state.zone && isValidZone(state.zone) ? state.zone : local;
  const zoneOptions = useMemo(() => {
    const zones = timeZones();
    // A zone chosen on a system that listed it stays offered here (lists differ between versions).
    if (zone !== local && !zones.includes(zone)) zones.push(zone);
    return [{ value: '', label: t.localZone(local) }, ...zones.map((z) => ({ value: z, label: z }))];
  }, [local, zone, t]);

  const parsed = useMemo(() => parseMoment(input, unit, zone), [input, unit, zone]);
  const rows = useMemo(() => (parsed?.ok ? resultRows(t, parsed.ms, zone, now) : null), [t, parsed, zone, now]);
  const offsetAt = parsed?.ok ? parsed.ms : now;

  let error: string | undefined;
  let hint: string = t.hint;
  if (parsed && !parsed.ok) error = parsed.error === 'invalid' ? t.errors.invalid(input.trim()) : t.errors[parsed.error];
  else if (parsed?.ok) hint = parsed.readAs === 'isoInZone' ? t.readAs.isoInZone(zone) : t.readAs[parsed.readAs];

  const fillNow = () => {
    const ms = Date.now();
    patch({ input: String(unit === 'ms' ? ms : Math.floor(ms / 1000)) });
  };

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={t.unit}
          value={unit}
          options={[
            { value: 'auto', label: t.auto },
            { value: 's', label: t.seconds },
            { value: 'ms', label: t.milliseconds },
          ]}
          onChange={(unit) => patch({ unit })}
        />
        <div className="flex items-center gap-2">
          <SelectOption label={t.zone} value={zone === state.zone ? zone : ''} options={zoneOptions} onChange={(z) => patch({ zone: z })} className="w-64" />
          <span className="wd-text-pencil-note text-ink-muted">UTC{formatOffset(zoneOffset(offsetAt, zone))}</span>
        </div>
      </OptionBar>
      <div className="flex max-w-prose flex-col">
        <label htmlFor={id} className="field-label">
          {t.moment}
        </label>
        <div className="flex items-center gap-3">
          <TextInput
            id={id}
            value={state.input}
            onChange={(e) => patch({ input: e.target.value })}
            placeholder={t.placeholder}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            aria-invalid={error ? true : undefined}
            aria-describedby={`${id}-note`}
            className="min-w-0 flex-1 font-mono"
          />
          <Button size="sm" onClick={fillNow}>
            {t.now}
          </Button>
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
      {rows && <ResultList rows={rows} label={t.results} />}
    </div>
  );
}
