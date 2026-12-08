import { useDeferredValue, useEffect, useId, useMemo } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { Button } from '@/components/ui/Button';
import { TextInput } from '@/components/ui/Field';
import { Choice, clamp, NumberOption, OptionBar, Toggle } from '../components/Options';
import { PaneButton, TextPane } from '../components/TextPane';
import { position } from '../lib/text';
import { useToolState, type ToolChoices } from '../store';
import { ResultList, type ResultRow } from '../components/ResultList';
import { generateUuids, readUuid, styleUuid, type UuidInfo, type Version } from './logic';

const NO_UUIDS: string[] = [];
/** `uuids`: the last batch, in the standard form (the style is applied when shown); never remembered. */
const DEFAULTS = { count: 5, version: '4' as Version, upper: false, hyphens: true, braces: false, uuids: NO_UUIDS, read: '' };
const PERSIST = ['count', 'version', 'upper', 'hyphens', 'braces'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { version: ['4', '7'] };

const make = (count: number, version: Version) => generateUuids(clamp(count, 1, 1000), version);

function infoRows(t: typeof S.tool.uuid, info: UuidInfo): ResultRow[] {
  const rows: ResultRow[] = [{ label: t.standard, value: info.uuid }];
  if (info.special) return [...rows, { label: t.kind, value: t[info.special] }];
  if (info.variant === 'rfc') rows.push({ label: t.versionRow, value: String(info.version), note: t.versionNames[info.version] || t.unknownVersion });
  rows.push({ label: t.variant, value: t.variants[info.variant] });
  if (info.time !== null) {
    const local = new Intl.DateTimeFormat(dateLocale(), { dateStyle: 'medium', timeStyle: 'medium' }).format(info.time);
    rows.push({ label: t.time, value: new Date(info.time).toISOString(), note: local });
  }
  return rows;
}

/** UUID: a batch of v4 or v7 UUIDs in the chosen style, and what a pasted UUID says (version, variant, time). */
export default function UuidTool() {
  const t = S.tool.uuid;
  const id = useId();
  const [state, patch] = useToolState('uuid', DEFAULTS, PERSIST, CHOICES);
  // A remembered version counts only while it is still a choice.
  const version: Version = state.version === '7' ? '7' : '4';

  // The first visit makes a batch, so the tool opens with something to copy.
  const empty = state.uuids.length === 0;
  useEffect(() => {
    if (empty) patch({ uuids: make(state.count, version) });
  }, [empty, patch, state.count, version]);

  const output = useMemo(
    () => state.uuids.map((u) => styleUuid(u, { upper: state.upper, hyphens: state.hyphens, braces: state.braces })).join('\n'),
    [state.uuids, state.upper, state.hyphens, state.braces],
  );

  const read = useDeferredValue(state.read);
  const parsed = useMemo(() => readUuid(read), [read]);
  const rows = useMemo(() => (parsed?.ok ? infoRows(t, parsed.info) : null), [t, parsed]);
  let error: string | undefined;
  if (parsed && !parsed.ok) {
    const e = parsed.error;
    if (e.code === 'badChar') {
      const { line, column } = position(read, e.index);
      error = S.tools.errorAt(line, column, t.errors.badChar(e.char));
    } else error = e.code === 'badLength' ? t.errors.badLength(e.digits) : t.errors.badHyphens;
  }

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <NumberOption label={t.count} value={state.count} min={1} max={1000} onChange={(count) => patch({ count, uuids: make(count, version) })} />
        <Choice
          label={t.version}
          value={version}
          options={[
            { value: '4', label: t.v4 },
            { value: '7', label: t.v7 },
          ]}
          onChange={(v) => patch({ version: v, uuids: make(state.count, v) })}
        />
        <Toggle label={t.upper} checked={state.upper} onChange={(upper) => patch({ upper })} />
        <Toggle label={t.hyphens} checked={state.hyphens} onChange={(hyphens) => patch({ hyphens })} />
        <Toggle label={t.braces} checked={state.braces} onChange={(braces) => patch({ braces })} />
        <Button variant="primary" size="sm" onClick={() => patch({ uuids: make(state.count, version) })}>
          {t.generate}
        </Button>
      </OptionBar>
      <TextPane label={t.output} value={output} rows={Math.min(12, Math.max(3, state.uuids.length))} wrap={false} className="max-w-prose" />
      <div className="flex max-w-prose flex-col">
        <label htmlFor={id} className="field-label">
          {t.read}
        </label>
        <div className="flex items-center gap-3">
          <TextInput
            id={id}
            value={state.read}
            onChange={(e) => patch({ read: e.target.value })}
            placeholder={t.readPlaceholder}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            aria-invalid={error ? true : undefined}
            aria-describedby={`${id}-note`}
            className="min-w-0 flex-1 font-mono"
          />
          <PaneButton disabled={!state.read} onClick={() => patch({ read: '' })}>
            {S.tools.clear}
          </PaneButton>
        </div>
        {error ? (
          <p id={`${id}-note`} role="alert" className="wd-text-caption mt-1 text-danger">
            {error}
          </p>
        ) : (
          <p id={`${id}-note`} className="wd-text-caption mt-1 text-ink-muted">
            {t.readHint}
          </p>
        )}
      </div>
      {rows && <ResultList rows={rows} label={t.results} />}
    </div>
  );
}
