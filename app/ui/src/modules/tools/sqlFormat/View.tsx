import { useEffect, useMemo, useRef, useState } from 'react';
import { S } from '@/lib/strings';
import { Choice, clamp, NumberOption, OptionBar, Panes, SelectOption } from '../components/Options';
import { TextPane } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { DIALECT_IDS, DIALECTS, type Dialect, type FormatResult, type Indent, type KeywordCase, type SqlError, type SqlOptions } from './options';
import { SqlRunner } from './runner';

const DEFAULTS = { input: '', dialect: 'sql' as Dialect, keywordCase: 'upper' as KeywordCase, indent: '2' as Indent, blankLines: 1 };
const PERSIST = ['dialect', 'keywordCase', 'indent', 'blankLines'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { dialect: DIALECT_IDS, keywordCase: ['upper', 'lower', 'preserve'], indent: ['2', '4', 'tab'] };
const MAX_BLANK_LINES = 5;

const SAMPLE =
  "select u.id, u.name, count(o.id) as orders, sum(o.total) as spent from users u left join orders o on o.user_id = u.id where u.created_at >= '2026-01-01' and (u.status = 'active' or u.vip = true) group by u.id, u.name having count(o.id) > 3 order by spent desc limit 10; update users set vip = true where id in (select user_id from orders group by user_id having sum(total) > 1000);";

/** Typing waits this long before the next run. */
const DEBOUNCE_MS = 150;
/** A run still going after this says so. */
const SLOW_MS = 300;

/** The formatted SQL, made in a worker a moment after typing stops (at once the first time); `null` with no SQL. */
function useFormatted(text: string, options: SqlOptions): { result: FormatResult | null; slow: boolean } {
  const runner = useRef<SqlRunner | null>(null);
  const ranOnce = useRef(false);
  const [result, setResult] = useState<FormatResult | null>(null);
  const [slow, setSlow] = useState(false);

  useEffect(() => {
    const r = new SqlRunner();
    runner.current = r;
    return () => r.dispose();
  }, []);

  const hasText = text.trim() !== '';
  const { dialect, keywordCase, indent, blankLines } = options;
  useEffect(() => {
    const r = runner.current;
    if (!r) return;
    if (!hasText) {
      r.cancel();
      return;
    }
    let slowTimer: ReturnType<typeof setTimeout> | undefined;
    const start = setTimeout(
      () => {
        slowTimer = setTimeout(() => setSlow(true), SLOW_MS);
        r.run({ text, options: { dialect, keywordCase, indent, blankLines } }, (done) => {
          clearTimeout(slowTimer);
          setSlow(false);
          setResult(done);
        });
      },
      ranOnce.current ? DEBOUNCE_MS : 0,
    );
    ranOnce.current = true;
    return () => {
      clearTimeout(start);
      clearTimeout(slowTimer);
    };
  }, [hasText, text, dialect, keywordCase, indent, blankLines]);

  return { result: hasText ? result : null, slow: hasText && slow };
}

/** The error in words, where it is, with what to check. */
function sqlErrorText(e: SqlError, dialect: string): string {
  const t = S.tool.sqlFormat.errors;
  switch (e.code) {
    case 'unexpectedChar':
      return S.tools.errorAt(e.line, e.column, t.unexpectedChar(e.found, dialect));
    case 'unclosedQuote':
      return S.tools.errorAt(e.line, e.column, t.unclosedQuote(e.quote));
    case 'unexpectedToken':
      // A long string or name is cut short: the place says the rest.
      return S.tools.errorAt(e.line, e.column, t.unexpectedToken(e.found.length > 40 ? `${e.found.slice(0, 40)}…` : e.found, dialect));
    case 'unexpectedEnd':
      return S.tools.errorAt(e.line, e.column, t.unexpectedEnd);
    case 'invalid':
      return t.invalid(dialect);
    case 'failed':
      return t.failed(e.message);
  }
}

/** SQL Formatter: one clause per line in the chosen dialect, keywords in upper or lower case or as written. */
export default function SqlFormatTool() {
  const t = S.tool.sqlFormat;
  const [state, patch] = useToolState('sqlFormat', DEFAULTS, PERSIST, CHOICES);
  const blankLines = clamp(state.blankLines, 0, MAX_BLANK_LINES);
  const { result, slow } = useFormatted(state.input, { dialect: state.dialect, keywordCase: state.keywordCase, indent: state.indent, blankLines });
  const dialects = useMemo(() => DIALECTS.map(([value, label]) => ({ value, label: label || t.standard })), [t]);
  const dialectName = dialects.find((d) => d.value === state.dialect)?.label ?? t.standard;

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <SelectOption label={t.dialect} value={state.dialect} options={dialects} onChange={(dialect) => patch({ dialect })} className="w-48" />
        <Choice
          label={t.keywords}
          value={state.keywordCase}
          options={[
            { value: 'upper', label: t.upper },
            { value: 'lower', label: t.lower },
            { value: 'preserve', label: t.preserve },
          ]}
          onChange={(keywordCase) => patch({ keywordCase })}
        />
        <Choice
          label={t.indent}
          value={state.indent}
          options={[
            { value: '2', label: t.spaces(2) },
            { value: '4', label: t.spaces(4) },
            { value: 'tab', label: t.tab },
          ]}
          onChange={(indent) => patch({ indent })}
        />
        <NumberOption label={t.blankLines} value={state.blankLines} min={0} max={MAX_BLANK_LINES} onChange={(n) => patch({ blankLines: n })} />
      </OptionBar>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={t.placeholder}
          sample={SAMPLE}
          wrap={false}
          rows={20}
          error={result && !result.ok ? sqlErrorText(result.error, dialectName) : undefined}
          hint={t.hint}
        />
        <TextPane label={S.tools.output} value={result?.ok ? result.text : ''} wrap={false} rows={20} hint={slow ? t.formatting : undefined} />
      </Panes>
    </div>
  );
}
