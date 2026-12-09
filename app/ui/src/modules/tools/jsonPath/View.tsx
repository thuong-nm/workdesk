import { memo, useEffect, useId, useMemo, useRef, useState } from 'react';
import { S } from '@/lib/strings';
import { TextInput } from '@/components/ui/Field';
import { Choice, OptionBar, Panes } from '../components/Options';
import { CopyButton, CopyIconButton, PaneButton, TextPane } from '../components/TextPane';
import { jsonErrorText } from '../jsonFormat/errors';
import { useToolState, type ToolChoices } from '../store';
import type { OutputKind, Row } from './logic';
import { parseQuery, usesRegex, type QueryError, type QueryWarning } from './parse';
import { JsonPathRunner, TIMEOUT_MS, type Outcome } from './runner';

type Format = 'pretty' | 'compact';

const DEFAULTS = { input: '', query: '', format: 'pretty' as Format, output: 'values' as OutputKind };
const PERSIST = ['format', 'output'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { format: ['pretty', 'compact'], output: ['values', 'paths'] };

// The bookstore of RFC 9535 (Figure 1), which the examples query.
const SAMPLE = `{
  "store": {
    "book": [
      {
        "category": "reference",
        "author": "Nigel Rees",
        "title": "Sayings of the Century",
        "price": 8.95
      },
      {
        "category": "fiction",
        "author": "Evelyn Waugh",
        "title": "Sword of Honour",
        "price": 12.99
      },
      {
        "category": "fiction",
        "author": "Herman Melville",
        "title": "Moby Dick",
        "isbn": "0-553-21311-3",
        "price": 8.99
      },
      {
        "category": "fiction",
        "author": "J. R. R. Tolkien",
        "title": "The Lord of the Rings",
        "isbn": "0-395-19395-8",
        "price": 22.99
      }
    ],
    "bicycle": {
      "color": "red",
      "price": 399
    }
  }
}`;

const EXAMPLES: readonly [keyof typeof S.tool.jsonPath.exampleNotes, string][] = [
  ['authors', '$.store.book[*].author'],
  ['allAuthors', '$..author'],
  ['store', '$.store.*'],
  ['prices', '$.store..price'],
  ['third', '$..book[2]'],
  ['last', '$..book[-1]'],
  ['union', '$..book[0,1]'],
  ['slice', '$..book[:2]'],
  ['isbn', '$..book[?@.isbn]'],
  ['cheap', '$..book[?@.price<10]'],
  ['all', '$..*'],
  ['match', "$..book[?match(@.author, 'J.*')]"],
  ['length', '$..book[?length(@.title) > 15]'],
];

/** Typing waits this long before the next run. */
const DEBOUNCE_MS = 150;
/** A run still going after this says so. */
const SLOW_MS = 300;

/** The last finished run, made in the worker a moment after typing stops (at once the first time). */
function useJsonPathRun(json: string, query: string, pretty: boolean, output: OutputKind): { outcome: Outcome | null; slow: boolean } {
  const runner = useRef<JsonPathRunner | null>(null);
  const ranOnce = useRef(false);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [slow, setSlow] = useState(false);

  useEffect(() => {
    const r = new JsonPathRunner();
    runner.current = r;
    return () => r.dispose();
  }, []);

  useEffect(() => {
    const r = runner.current;
    if (!r) return;
    if (!json.trim()) {
      r.cancel();
      return;
    }
    let slowTimer: ReturnType<typeof setTimeout> | undefined;
    const start = setTimeout(
      () => {
        slowTimer = setTimeout(() => setSlow(true), SLOW_MS);
        r.run({ json, query, pretty, output }, (done) => {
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
  }, [json, query, pretty, output]);

  return { outcome, slow };
}

/** Column (1-based, in characters) of offset `at` in the query. */
const column = (query: string, at: number) => Array.from(query.slice(0, at)).length + 1;

/** The query error in words, with its column. */
function queryErrorText(query: string, e: QueryError): string {
  const t = S.tool.jsonPath;
  const m = t.errors;
  const found = e.found === undefined ? t.end : `“${e.found}”`;
  const text = e.text ?? '';
  const fix = e.fix ?? '';
  const fn = e.fn ?? '';
  const open = column(query, e.open ?? 0);
  const message: string = (() => {
    switch (e.code) {
      case 'empty':
      case 'leadingSpace':
      case 'trailingSpace':
      case 'currentOutsideFilter':
      case 'spaceAfterDot':
      case 'dotBeforeBracket':
      case 'emptyBrackets':
      case 'trailingComma':
      case 'missingQuestion':
      case 'scriptExpression':
      case 'controlChar':
      case 'singleEquals':
      case 'singleAnd':
      case 'singlePipe':
      case 'regexOperator':
      case 'compareTest':
      case 'notComparison':
      case 'literalTest':
      case 'chainedComparison':
      case 'tooDeep':
        return m[e.code];
      case 'noRoot':
        return m.noRoot(found, e.fix);
      case 'missingDot':
        return m.missingDot(fix);
      case 'expectedSegment':
        return m.expectedSegment(found);
      case 'badShorthand':
        return m.badShorthand(found);
      case 'digitName':
        return m.digitName(fix);
      case 'quoteName':
        return m.quoteName(text, fix);
      case 'expectedAfterDescendant':
        return m.expectedAfterDescendant(found);
      case 'unclosedBracket':
        return m.unclosedBracket(open, found);
      case 'expectedSelector':
        return m.expectedSelector(found);
      case 'unquotedName':
        return m.unquotedName(fix);
      case 'unclosedString':
        return m.unclosedString(open, text);
      case 'badEscape':
        return m.badEscape(text);
      case 'loneSurrogate':
        return m.loneSurrogate(text);
      case 'badInt':
        return m.badInt(text);
      case 'intRange':
        return m.intRange(text);
      case 'badNumber':
        return m.badNumber(text);
      case 'expectedOperand':
        return m.expectedOperand(found);
      case 'unclosedParen':
        return m.unclosedParen(open, found);
      case 'tripleEquals':
        return m.tripleEquals(text, fix);
      case 'logicWord':
        return m.logicWord(text);
      case 'literalCase':
        return m.literalCase(text, fix);
      case 'bareWord':
        return m.bareWord(text);
      case 'spaceBeforeParen':
        return m.spaceBeforeParen(fn);
      case 'unknownFunction':
        return m.unknownFunction(fn);
      case 'arity':
        return m.arity(fn, e.count ?? 1);
      case 'argNotSingular':
        return m.argNotSingular(fn, text);
      case 'argNotValue':
        return m.argNotValue(fn);
      case 'argNotNodes':
        return m.argNotNodes(fn);
      case 'argNotLogical':
        return m.argNotLogical(fn);
      case 'compareNotSingular':
        return m.compareNotSingular(text);
      case 'compareLogical':
        return m.compareLogical(fn);
      case 'testValue':
        return m.testValue(fn);
    }
  })();
  return t.columnAt(column(query, e.at), message);
}

function warningText(query: string, w: QueryWarning): string {
  const t = S.tool.jsonPath.warnings;
  const h = w.hint;
  const hint = !h
    ? ''
    : h.kind === 'shorthand'
      ? t.shorthand(h.text, h.fix)
      : h.kind === 'boundary'
        ? t.boundary(h.text)
        : h.kind === 'backref'
          ? t.backref(h.text)
          : t[h.kind];
  return S.tool.jsonPath.columnAt(column(query, w.at), hint ? `${t.badRegex(w.fn, w.offset + 1)} ${hint}` : t.badRegex(w.fn, w.offset + 1));
}

/** The query again, the character at fault on a swash (a space when the query ended too early). */
function Caret({ query, at }: { query: string; at: number }) {
  const ch = at < query.length ? String.fromCodePoint(query.codePointAt(at)!) : ' ';
  return (
    <p aria-hidden className="wd-text-code mt-1 overflow-x-auto whitespace-pre text-ink-muted">
      {query.slice(0, at)}
      <mark className="rounded-swash bg-highlight-red text-on-highlight">{ch}</mark>
      {query.slice(at + ch.length)}
    </p>
  );
}

/** #, the Normalized Path (with its copy button) and the value, for the first MAX_ROWS matches. */
const MatchTable = memo(function MatchTable({ rows, count }: { rows: Row[]; count: number }) {
  const t = S.tool.jsonPath;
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
                {t.columns.path}
              </th>
              <th scope="col" className={th}>
                {t.columns.value}
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r, i) => (
              <tr key={i} className="border-b-thin border-ink-faint align-top">
                <td className="wd-text-body px-2 py-1 text-ink-muted">{i + 1}</td>
                <td className="px-2 py-1">
                  <div className="flex items-start gap-1">
                    <code className="wd-text-code min-w-0 flex-1 break-all py-1 text-ink">{r.path}</code>
                    <CopyIconButton text={r.path} label={t.copyPath} />
                  </div>
                </td>
                <td className="wd-text-code whitespace-pre-wrap break-all px-2 py-2 text-ink">
                  {r.value}
                  {r.cut && <span className="wd-text-caption text-ink-muted"> … {t.cut}</span>}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {count > rows.length && <p className="wd-text-caption mt-1 text-ink-muted">{t.rowLimit(rows.length)}</p>}
    </div>
  );
});

const noAutocorrect = { spellCheck: false, autoCapitalize: 'off', autoCorrect: 'off', autoComplete: 'off' } as const;

/**
 * JSONPath Tester: an RFC 9535 query over JSON (our own evaluator, run in a worker that is stopped after a few
 * seconds), each match listed with its Normalized Path and value, and all of them as a JSON array.
 */
export default function JsonPathTool() {
  const t = S.tool.jsonPath;
  const [state, patch] = useToolState('jsonPath', DEFAULTS, PERSIST, CHOICES);
  const { input, query } = state;
  const queryId = useId();
  const matchesId = useId();

  // Parsing is instant and can't hang, so a query error shows as it is typed.
  const parsed = useMemo(() => (query ? parseQuery(query) : null), [query]);
  // An invalid query still has the JSON checked.
  const { outcome, slow } = useJsonPathRun(input, parsed?.ok ? query : '', state.format === 'pretty', state.output);

  const hasJson = input.trim() !== '';
  const shown = hasJson ? outcome : null;
  const result = shown?.kind === 'done' ? shown.result : null;
  const done = query && parsed?.ok && result?.kind === 'done' ? result : null;
  const jsonError = result?.kind === 'json' ? jsonErrorText(result.error) : undefined;
  const queryError = parsed && !parsed.ok ? parsed.error : null;

  let status: { text: string; hint?: string; danger?: boolean } | null = null;
  if (!hasJson) status = { text: t.noJson };
  else if (!query) status = { text: t.noQuery };
  else if (queryError || jsonError) status = null;
  else if (shown?.kind === 'timeout') {
    status = { text: t.timeout(TIMEOUT_MS / 1000), hint: usesRegex(shown.input.query) ? t.timeoutRegex : t.timeoutSize, danger: true };
  } else if (result?.kind === 'tooMany') status = { text: t.tooMany(result.limit), danger: true };
  else if (result?.kind === 'failed') status = { text: t.failed(result.message), danger: true };
  else if (done && done.count === 0) status = { text: t.noMatch };

  const pick = (example: string) => patch(hasJson ? { query: example } : { query: example, input: SAMPLE });

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={t.format}
          value={state.format}
          options={[
            { value: 'pretty', label: t.pretty },
            { value: 'compact', label: t.compact },
          ]}
          onChange={(format) => patch({ format })}
        />
        <Choice
          label={t.output}
          value={state.output}
          options={[
            { value: 'values', label: t.outputValues },
            { value: 'paths', label: t.outputPaths },
          ]}
          onChange={(output) => patch({ output })}
        />
      </OptionBar>

      <div className="flex flex-col">
        <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
          <label htmlFor={queryId} className="field-label mb-0">
            {t.query}
          </label>
          <div className="ml-auto flex flex-wrap items-center">
            <PaneButton disabled={!query} onClick={() => patch({ query: '' })}>
              {S.tools.clear}
            </PaneButton>
            <CopyButton text={query} />
          </div>
        </div>
        <TextInput
          id={queryId}
          value={query}
          placeholder={t.queryPlaceholder}
          onChange={(e) => patch({ query: e.target.value })}
          aria-invalid={queryError ? true : undefined}
          className="font-mono"
          {...noAutocorrect}
        />
        {queryError ? (
          <div role="alert" className="mt-1">
            <p className="wd-text-caption whitespace-pre-wrap text-danger">{queryErrorText(query, queryError)}</p>
            <Caret query={query} at={queryError.at} />
          </div>
        ) : parsed?.ok && parsed.warnings.length > 0 ? (
          parsed.warnings.map((w, i) => (
            <p key={i} className="wd-text-caption mt-1 text-ink-muted">
              {warningText(query, w)}
            </p>
          ))
        ) : (
          <p className="wd-text-caption mt-1 text-ink-muted">{t.flavour}</p>
        )}
        <div role="group" aria-label={t.examples} className="mt-2 flex flex-wrap items-center gap-1">
          <span aria-hidden className="wd-text-pencil-note mr-1 text-ink-muted">
            {t.examples}
          </span>
          {EXAMPLES.map(([note, example]) => (
            <button
              key={example}
              type="button"
              title={t.exampleNotes[note]}
              onClick={() => pick(example)}
              className="wd-text-code rounded-swash border-thin border-ink-muted px-2 text-ink hover:bg-surface-sunken"
            >
              {example}
            </button>
          ))}
        </div>
      </div>

      <Panes>
        <TextPane
          label={t.json}
          value={input}
          onChange={(text) => patch({ input: text })}
          placeholder={t.placeholder}
          sample={SAMPLE}
          wrap={false}
          rows={16}
          error={jsonError}
        />
        <TextPane
          label={S.tools.output}
          value={done && (done.shown > 0 || done.count === 0) ? done.output : ''}
          wrap={false}
          rows={16}
          hint={
            !done
              ? undefined
              : done.shown === 0 && done.count > 0
                ? t.outputTooLong
                : done.shown < done.count
                  ? t.outputCut(done.shown, done.count)
                  : t.count(done.count)
          }
        />
      </Panes>

      <section aria-labelledby={matchesId} className="flex flex-col">
        <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
          <h3 id={matchesId} className="field-label mb-0">
            {t.matches}
          </h3>
          {done && <span className="wd-text-pencil-note text-ink-muted">{t.count(done.count)}</span>}
          {slow && hasJson && <span className="wd-text-pencil-note text-ink-muted">{t.running}</span>}
        </div>
        {status ? (
          <div role={status.danger ? 'alert' : undefined}>
            <p className={status.danger ? 'wd-text-body text-danger' : 'wd-text-body text-ink-muted'}>{status.text}</p>
            {status.hint && <p className="wd-text-caption mt-1 text-ink-muted">{status.hint}</p>}
          </div>
        ) : (
          done && done.count > 0 && <MatchTable rows={done.rows} count={done.count} />
        )}
      </section>
    </div>
  );
}
