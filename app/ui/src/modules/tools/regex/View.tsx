import { memo, useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { TextInput } from '@/components/ui/Field';
import { Switch } from '@/components/ui/Switch';
import { CopyButton, PaneButton, TextPane } from '../components/TextPane';
import { useToolState } from '../store';
import { FLAGS, MAX_MATCHES, normalizeFlags, toggleFlag, type Flag, type Group, type Match, type RegexInput } from './logic';
import { RegexRunner, TIMEOUT_MS, type Outcome } from './runner';

const DEFAULTS = { pattern: '', flags: 'g', text: '', replacement: '' };
const PERSIST = ['flags'] as const;

const SAMPLE_PATTERN = '\\b(?<year>\\d{4})-(?<month>\\d{2})-(?<day>\\d{2})\\b';
const SAMPLE_REPLACEMENT = '$<day>/$<month>/$<year>';

/** Typing waits this long before the next run. */
const DEBOUNCE_MS = 150;
/** A run still going after this says so. */
const SLOW_MS = 300;
/** The table lists this many matches; the highlighted text marks them all. */
const TABLE_ROWS = 200;
/** A match or group longer than this is cut in the table. */
const CELL_CHARS = 200;

/** The last finished run of `input`, made in the worker a moment after typing stops (at once the first time). */
function useRegexRun(input: RegexInput): { outcome: Outcome | null; slow: boolean } {
  const runner = useRef<RegexRunner | null>(null);
  const ranOnce = useRef(false);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [slow, setSlow] = useState(false);

  useEffect(() => {
    const r = new RegexRunner();
    runner.current = r;
    return () => r.dispose();
  }, []);

  const { pattern, flags, text, replacement } = input;
  useEffect(() => {
    const r = runner.current;
    if (!r) return;
    if (!pattern) {
      r.cancel();
      return;
    }
    let slowTimer: ReturnType<typeof setTimeout> | undefined;
    const start = setTimeout(
      () => {
        slowTimer = setTimeout(() => setSlow(true), SLOW_MS);
        r.run({ pattern, flags, text, replacement }, (done) => {
          clearTimeout(slowTimer);
          setSlow(false);
          setOutcome(done);
        });
      },
      ranOnce.current ? DEBOUNCE_MS : 0,
    );
    ranOnce.current = true;
    return () => {
      clearTimeout(start);
      clearTimeout(slowTimer);
    };
  }, [pattern, flags, text, replacement]);

  return { outcome, slow };
}

/** The first `CELL_CHARS` characters of `value`, "…" when cut (never half a surrogate pair). */
function cut(value: string): string {
  if (value.length <= CELL_CHARS) return value;
  const end = /[\uD800-\uDBFF]/.test(value[CELL_CHARS - 1]) ? CELL_CHARS - 1 : CELL_CHARS;
  return `${value.slice(0, end)}…`;
}

/** A match's or a group's text in the table; an empty one and a group that took no part say so. */
function Value({ value }: { value: string | undefined }) {
  const t = S.tool.regex;
  if (value === undefined) return <span className="wd-text-caption text-ink-muted">{t.unmatched}</span>;
  if (value === '') return <span className="wd-text-caption text-ink-muted">{t.empty}</span>;
  return <span className="wd-text-code whitespace-pre-wrap break-all text-ink">{cut(value)}</span>;
}

/** A match's groups: `$1 · name` and what each captured. */
function Groups({ groups }: { groups: Group[] }) {
  const t = S.tool.regex;
  return (
    <dl className="flex flex-col gap-half">
      {groups.map((g) => (
        <div key={g.number} className="flex items-baseline gap-2" title={g.index === undefined ? undefined : t.groupTitle(g.index)}>
          <dt className="wd-text-caption shrink-0 text-ink-muted">
            <span className="font-mono">${g.number}</span>
            {g.name && ` · ${g.name}`}
          </dt>
          <dd className="min-w-0">
            <Value value={g.value} />
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** The text with each match on a swash (yellow and blue in turn, so neighbours stay apart); an empty match is a caret. */
const Highlighted = memo(function Highlighted({ text, matches }: { text: string; matches: Match[] }) {
  const t = S.tool.regex;
  const parts: ReactNode[] = [];
  let at = 0;
  let painted = 0;
  matches.forEach((m, i) => {
    if (m.index > at) parts.push(text.slice(at, m.index));
    if (m.end === m.index) {
      parts.push(
        <span
          key={i}
          title={t.emptyMatchTitle(i + 1, m.line, m.column)}
          className="inline-block h-4 w-0 border-l border-ink align-text-bottom"
        />,
      );
    } else {
      parts.push(
        <mark
          key={i}
          title={t.matchTitle(i + 1, m.line, m.column)}
          className={cn('box-decoration-clone rounded-swash text-on-highlight', painted % 2 === 0 ? 'bg-highlight-yellow' : 'bg-highlight-blue')}
        >
          {m.text}
        </mark>,
      );
      painted++;
    }
    at = m.end;
  });
  if (at < text.length) parts.push(text.slice(at));
  return <>{parts}</>;
});

/** #, line:column, the match and its groups, for the first TABLE_ROWS matches. */
const MatchTable = memo(function MatchTable({ matches }: { matches: Match[] }) {
  const t = S.tool.regex;
  const rows = matches.length > TABLE_ROWS ? matches.slice(0, TABLE_ROWS) : matches;
  const hasGroups = matches[0].groups.length > 0;
  const th = 'wd-text-label px-2 py-1 text-left font-normal text-ink-muted';
  return (
    <div className="flex flex-col">
      <div className="overflow-x-auto">
        <table className="w-full border-collapse">
          <thead>
            <tr className="border-b-thin border-ink-faint">
              <th scope="col" className={th}>
                {t.columns.number}
              </th>
              <th scope="col" className={th}>
                {t.columns.position}
              </th>
              <th scope="col" className={th}>
                {t.columns.match}
              </th>
              {hasGroups && (
                <th scope="col" className={th}>
                  {t.columns.groups}
                </th>
              )}
            </tr>
          </thead>
          <tbody>
            {rows.map((m, i) => (
              <tr key={m.index} className="border-b-thin border-ink-faint align-top">
                <td className="wd-text-body px-2 py-1 text-ink-muted">{i + 1}</td>
                <td className="wd-text-code whitespace-nowrap px-2 py-1 text-ink-muted" title={t.positionTitle(m.line, m.column, m.index)}>
                  {m.line}:{m.column}
                </td>
                <td className="px-2 py-1">
                  <Value value={m.text} />
                </td>
                {hasGroups && (
                  <td className="px-2 py-1">
                    <Groups groups={m.groups} />
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {matches.length > TABLE_ROWS && <p className="wd-text-caption mt-1 text-ink-muted">{t.tableLimit(TABLE_ROWS)}</p>}
    </div>
  );
});

/** A flag's switch, its letter and its name; what it does in the tooltip. */
function FlagToggle({ flag, on, onChange }: { flag: Flag; on: boolean; onChange: (on: boolean) => void }) {
  const t = S.tool.regex;
  return (
    <div className="flex items-center gap-2" title={t.flagHints[flag]}>
      <Switch label={`${flag}: ${t.flagNames[flag]}`} checked={on} onChange={onChange} />
      <span aria-hidden className="wd-text-body cursor-pointer text-ink" onClick={() => onChange(!on)}>
        <span className="font-mono">{flag}</span> {t.flagNames[flag]}
      </span>
    </div>
  );
}

const noAutocorrect = { spellCheck: false, autoCapitalize: 'off', autoCorrect: 'off', autoComplete: 'off' } as const;

/**
 * Regular Expression: a JavaScript expression and its flags over a test text, run in a worker (a run that hangs is
 * stopped after 2 s); the matches highlighted and listed with their groups, and the text with them replaced.
 */
export default function RegexTool() {
  const t = S.tool.regex;
  const [state, patch] = useToolState('regex', DEFAULTS, PERSIST);
  const { pattern, text, replacement } = state;
  const flags = normalizeFlags(state.flags);
  const { outcome, slow } = useRegexRun({ pattern, flags, text, replacement });
  const patternId = useId();
  const replaceId = useId();
  const matchesId = useId();

  // Compiling is instant and can't hang, so a syntax error shows as it is typed, and the literal is ready to copy.
  const compiled = useMemo(() => {
    if (!pattern) return { literal: '', error: '' };
    try {
      return { literal: String(new RegExp(pattern, flags)), error: '' };
    } catch (e) {
      return { literal: '', error: e instanceof Error ? e.message : String(e) };
    }
  }, [pattern, flags]);

  const shown = pattern && !compiled.error ? outcome : null;
  const result = shown?.kind === 'done' ? shown.result : null;
  const ok = result?.ok ? result : null;

  const problem: { message: string; hint?: string } | null = compiled.error
    ? { message: `${t.invalid} ${compiled.error}`, hint: t.invalidHint }
    : shown?.kind === 'timeout'
      ? { message: t.timeout, hint: t.timeoutHint(TIMEOUT_MS / 1000) }
      : result && !result.ok
        ? { message: `${result.error === 'syntax' ? t.invalid : t.failed} ${result.message}` }
        : null;

  const fillSample = () =>
    patch({
      pattern: SAMPLE_PATTERN,
      text: t.sampleText,
      replacement: SAMPLE_REPLACEMENT,
      flags: toggleFlag(toggleFlag(flags, 'g', true), 'y', false),
    });

  let preview: ReactNode;
  if (!text) preview = <span className="wd-text-body text-ink-muted">{t.noText}</span>;
  else if (!pattern) preview = <span className="wd-text-body text-ink-muted">{t.noPattern}</span>;
  else if (ok && shown) preview = <Highlighted text={shown.input.text} matches={ok.matches} />;
  else preview = text;

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col">
        <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
          <label htmlFor={patternId} className="field-label mb-0">
            {t.expression}
          </label>
          <div className="ml-auto flex flex-wrap items-center">
            <PaneButton onClick={fillSample}>{S.tools.sample}</PaneButton>
            <PaneButton disabled={!pattern} onClick={() => patch({ pattern: '' })}>
              {S.tools.clear}
            </PaneButton>
            <CopyButton text={compiled.literal} label={t.copyLiteral} />
          </div>
        </div>
        <div className="flex items-center gap-1">
          <span aria-hidden className="wd-text-body font-mono text-ink-muted">
            /
          </span>
          <TextInput
            id={patternId}
            value={pattern}
            placeholder={t.placeholder}
            onChange={(e) => patch({ pattern: e.target.value })}
            aria-invalid={problem ? true : undefined}
            className="min-w-0 flex-1 font-mono"
            {...noAutocorrect}
          />
          <span aria-hidden className="wd-text-body font-mono text-ink-muted">
            /{flags}
          </span>
        </div>
        {problem && (
          <div role="alert" className="mt-1">
            <p className="wd-text-caption whitespace-pre-wrap text-danger">{problem.message}</p>
            {problem.hint && <p className="wd-text-caption text-ink-muted">{problem.hint}</p>}
          </div>
        )}
        <p className="wd-text-caption mt-1 text-ink-muted">{t.flavour}</p>
      </div>

      <div role="group" aria-label={t.flags} className="flex flex-wrap items-center gap-x-6 gap-y-2">
        <span aria-hidden className="wd-text-pencil-note text-ink-muted">
          {t.flags}
        </span>
        {FLAGS.map((f) => (
          <FlagToggle key={f} flag={f} on={flags.includes(f)} onChange={(on) => patch({ flags: toggleFlag(flags, f, on) })} />
        ))}
      </div>

      <TextPane label={t.testText} value={text} onChange={(value) => patch({ text: value })} placeholder={t.textPlaceholder} rows={8} />

      <section aria-labelledby={matchesId} className="flex flex-col gap-3">
        <div className="flex flex-col">
          <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
            <h3 id={matchesId} className="field-label mb-0">
              {t.matches}
            </h3>
            {ok && <span className="wd-text-pencil-note text-ink-muted">{t.count(ok.matches.length)}</span>}
            {slow && pattern && <span className="wd-text-pencil-note text-ink-muted">{t.running}</span>}
          </div>
          <div className="wd-text-code max-h-72 min-h-12 overflow-auto whitespace-pre-wrap break-words rounded-swash border border-field-line bg-surface-sunken p-3 text-ink">
            {preview}
          </div>
          {ok && !ok.global && <p className="wd-text-caption mt-1 text-ink-muted">{t.firstOnly}</p>}
          {ok?.truncated && <p className="wd-text-caption mt-1 text-ink-muted">{t.truncated(MAX_MATCHES)}</p>}
        </div>
        {ok && ok.matches.length > 0 && <MatchTable matches={ok.matches} />}
      </section>

      <div className="flex flex-col">
        <label htmlFor={replaceId} className="field-label">
          {t.replaceWith}
        </label>
        <TextInput
          id={replaceId}
          value={replacement}
          placeholder={t.replacePlaceholder}
          onChange={(e) => patch({ replacement: e.target.value })}
          className="font-mono"
          {...noAutocorrect}
        />
        <p className="wd-text-caption mt-1 text-ink-muted">{t.replaceHint}</p>
      </div>
      <TextPane label={t.result} value={ok ? ok.replaced : ''} rows={8} />
    </div>
  );
}
