import { memo, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { Choice, OptionBar, Panes, Toggle } from '../components/Options';
import { CopyButton, PaneButton, TextPane } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { unifiedDiff, type DiffResult, type Granularity, type Part } from './logic';
import { DiffRunner, type DiffInput, type Outcome } from './runner';

type View = 'split' | 'inline';
type Compared = Extract<DiffResult, { ok: true }>;

const DEFAULTS = {
  a: '',
  b: '',
  granularity: 'word' as Granularity,
  view: 'split' as View,
  ignoreWhitespace: false,
  ignoreCase: false,
};
const PERSIST = ['granularity', 'view', 'ignoreWhitespace', 'ignoreCase'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { granularity: ['line', 'word', 'char'], view: ['split', 'inline'] };

const SAMPLE_A = [
  'Workdesk keeps your tasks and notes on this computer.',
  'It works offline and syncs when you sign in.',
  'Claude can read the board through MCP.',
  'Colours are stored as palette roles.',
  '',
  'Version 1.7',
].join('\n');
const SAMPLE_B = [
  'Workdesk keeps your tasks, notes and drawings on this computer.',
  'It works offline and syncs when you sign in.',
  'Colours are stored as palette roles, never as hex.',
  'Tools run locally too.',
  '',
  'Version 1.8',
].join('\n');

/** Typing waits this long before the next comparison. */
const DEBOUNCE_MS = 150;
/** A comparison still going after this says so. */
const SLOW_MS = 300;
/** Unchanged lines shown around a change; longer unchanged runs fold. */
const CONTEXT = 3;
/** A fold hides at least this many lines (hiding fewer saves nothing). */
const MIN_FOLD = 4;
/** At most this many lines are drawn. */
const MAX_ROWS = 2000;
/** The unified diff is made on the click: it may take this long. */
const PATCH_TIMEOUT_MS = 3000;

/** The last finished comparison of `input`, made in the worker a moment after typing stops (at once the first time). */
function useDiffRun(input: DiffInput): { outcome: Outcome | null; run: number; slow: boolean } {
  const runner = useRef<DiffRunner | null>(null);
  const ranOnce = useRef(false);
  const [state, setState] = useState<{ outcome: Outcome | null; run: number }>({ outcome: null, run: 0 });
  const [slow, setSlow] = useState(false);

  useEffect(() => {
    const r = new DiffRunner();
    runner.current = r;
    return () => r.dispose();
  }, []);

  const { a, b } = input;
  const { granularity, ignoreWhitespace, ignoreCase } = input.options;
  useEffect(() => {
    const r = runner.current;
    if (!r) return;
    if (!a && !b) {
      r.cancel();
      return;
    }
    let slowTimer: ReturnType<typeof setTimeout> | undefined;
    const start = setTimeout(
      () => {
        slowTimer = setTimeout(() => setSlow(true), SLOW_MS);
        r.run({ a, b, options: { granularity, ignoreWhitespace, ignoreCase } }, (outcome) => {
          clearTimeout(slowTimer);
          setSlow(false);
          setState((s) => ({ outcome, run: s.run + 1 }));
        });
      },
      ranOnce.current ? DEBOUNCE_MS : 0,
    );
    ranOnce.current = true;
    return () => {
      clearTimeout(start);
      clearTimeout(slowTimer);
    };
  }, [a, b, granularity, ignoreWhitespace, ignoreCase]);

  return { ...state, slow };
}

/** A changed run of text: on a red swash (struck through inline) or a green one, named for screen readers. */
function Mark({ part, strike }: { part: Part; strike?: boolean }) {
  const t = S.tool.textDiff;
  if (part.kind === 'same') return <>{part.text}</>;
  if (part.kind === 'removed') {
    return (
      <del className={cn('bg-highlight-red text-on-highlight', !strike && 'no-underline')}>
        <span className="sr-only">{t.removedMark}</span>
        {part.text}
      </del>
    );
  }
  return (
    <ins className="bg-highlight-green text-on-highlight no-underline">
      <span className="sr-only">{t.addedMark}</span>
      {part.text}
    </ins>
  );
}

/** A line's text; an empty line still takes a line's height. */
const LineText = ({ text }: { text: string }) => (text ? <>{text}</> : <br />);

/** A whole line removed or added, for a block compared by line (or one too big to compare by word). */
function WholeLine({ kind, text, strike }: { kind: 'removed' | 'added'; text: string; strike?: boolean }) {
  const t = S.tool.textDiff;
  const Tag = kind === 'removed' ? 'del' : 'ins';
  return (
    <Tag className={cn(kind === 'removed' && strike ? 'line-through' : 'no-underline')}>
      <span className="sr-only">{kind === 'removed' ? t.removedMark : t.addedMark}</span>
      <LineText text={text} />
    </Tag>
  );
}

/** One side's line in a changed block: its changed words marked, or the whole line when the block has no word detail. */
function SideLine({ parts, text, kind }: { parts: Part[] | undefined; text: string; kind: 'removed' | 'added' }) {
  const t = S.tool.textDiff;
  if (!parts) return <WholeLine kind={kind} text={text} />;
  return (
    <>
      <span className="sr-only">{kind === 'removed' ? t.removedMark : t.addedMark}</span>
      {parts.length ? parts.map((p, k) => <Mark key={k} part={p} />) : <br />}
    </>
  );
}

/** A folded run of unchanged lines: a button that shows them. */
function FoldButton({ count, onOpen }: { count: number; onOpen: () => void }) {
  return (
    <button type="button" onClick={onOpen} className="wd-text-pencil-note w-full px-2 py-1 text-left text-ink-muted hover:bg-surface-sunken hover:text-ink">
      {S.tool.textDiff.showUnchanged(count)}
    </button>
  );
}

/** Which lines of an unchanged block show: all, or the context at its ends around a fold. */
function foldOf(length: number, index: number, last: number, open: boolean): { head: number; tail: number; hidden: number } {
  const head = index === 0 ? 0 : CONTEXT;
  const tail = index === last ? 0 : CONTEXT;
  const hidden = length - head - tail;
  return open || hidden < MIN_FOLD ? { head: length, tail: 0, hidden: 0 } : { head, tail, hidden };
}

const numberCell = 'wd-text-code select-none whitespace-nowrap px-2 text-right align-top text-ink-muted';
const textCell = 'wd-text-code whitespace-pre-wrap break-words px-2 align-top text-ink';
const signCell = 'inline-block w-4 shrink-0 select-none text-ink-muted';

/** Rows to draw, up to MAX_ROWS lines: `push` says whether there was room, `truncated` that something was left out. */
function rowList() {
  const list = {
    rows: [] as ReactNode[],
    lines: 0,
    truncated: false,
    push(row: ReactNode, lines = 1): boolean {
      if (list.truncated) return false;
      if (list.lines + lines > MAX_ROWS && list.rows.length > 0) {
        list.truncated = true;
        return false;
      }
      list.rows.push(row);
      list.lines += lines;
      return true;
    },
  };
  return list;
}

/** The two texts in columns, aligned by line, with line numbers; changed lines washed red and green. */
function SplitDiff({ result, open, onOpen }: { result: Compared; open: ReadonlySet<number>; onOpen: (block: number) => void }) {
  const t = S.tool.textDiff;
  const list = rowList();
  const last = result.blocks.length - 1;

  const same = (key: string, oldNo: number, newNo: number, oldText: string, newText: string) => (
    <tr key={key}>
      <td className={numberCell}>{oldNo}</td>
      <td className={textCell}>
        <LineText text={oldText} />
      </td>
      <td className={numberCell}>{newNo}</td>
      <td className={textCell}>
        <LineText text={newText} />
      </td>
    </tr>
  );

  for (let bi = 0; bi <= last && !list.truncated; bi++) {
    const block = result.blocks[bi];
    if (block.kind === 'same') {
      const { head, tail, hidden } = foldOf(block.old.length, bi, last, open.has(bi));
      for (let k = 0; k < head; k++) {
        if (!list.push(same(`${bi}:${k}`, block.oldStart + k, block.newStart + k, block.old[k], block.new[k]))) break;
      }
      if (hidden > 0) {
        list.push(
          <tr key={`${bi}:fold`} className="border-y-thin border-ink-faint">
            <td colSpan={4} className="p-0">
              <FoldButton count={hidden} onOpen={() => onOpen(bi)} />
            </td>
          </tr>,
        );
        for (let k = block.old.length - tail; k < block.old.length; k++) {
          if (!list.push(same(`${bi}:${k}`, block.oldStart + k, block.newStart + k, block.old[k], block.new[k]))) break;
        }
      }
      continue;
    }
    const n = Math.max(block.removed.length, block.added.length);
    for (let k = 0; k < n; k++) {
      const hasOld = k < block.removed.length;
      const hasNew = k < block.added.length;
      const row = (
        <tr key={`${bi}:${k}`}>
          <td className={cn(numberCell, hasOld ? 'bg-tint-red' : 'bg-surface-sunken')}>{hasOld ? block.oldStart + k : ''}</td>
          <td className={cn(textCell, hasOld ? 'bg-tint-red' : 'bg-surface-sunken')}>
            {hasOld && <SideLine kind="removed" text={block.removed[k]} parts={block.detail?.left[k]} />}
          </td>
          <td className={cn(numberCell, hasNew ? 'bg-tint-green' : 'bg-surface-sunken')}>{hasNew ? block.newStart + k : ''}</td>
          <td className={cn(textCell, hasNew ? 'bg-tint-green' : 'bg-surface-sunken')}>
            {hasNew && <SideLine kind="added" text={block.added[k]} parts={block.detail?.right[k]} />}
          </td>
        </tr>
      );
      if (!list.push(row)) break;
    }
  }

  return (
    <>
      <div className="overflow-x-auto rounded-swash border border-field-line bg-surface py-1">
        <table className="w-full table-fixed border-collapse">
          <colgroup>
            <col className="w-12" />
            <col />
            <col className="w-12" />
            <col />
          </colgroup>
          <thead className="sr-only">
            <tr>
              <th scope="col">{`${t.original} · ${t.lineNumber}`}</th>
              <th scope="col">{t.original}</th>
              <th scope="col">{`${t.changed} · ${t.lineNumber}`}</th>
              <th scope="col">{t.changed}</th>
            </tr>
          </thead>
          <tbody>{list.rows}</tbody>
        </table>
      </div>
      {list.truncated && <p className="wd-text-caption mt-1 text-ink-muted">{t.rowLimit(MAX_ROWS)}</p>}
    </>
  );
}

/** The changed text in one column, the changes marked in it: removed struck through on red, added on green. */
function InlineDiff({ result, open, onOpen }: { result: Compared; open: ReadonlySet<number>; onOpen: (block: number) => void }) {
  const t = S.tool.textDiff;
  const list = rowList();
  const last = result.blocks.length - 1;

  const line = (key: string, sign: string, content: ReactNode, wash?: string) => (
    <div key={key} className={cn('flex', wash)}>
      <span aria-hidden className={signCell}>
        {sign}
      </span>
      <div className="min-w-0 flex-1">{content}</div>
    </div>
  );

  for (let bi = 0; bi <= last && !list.truncated; bi++) {
    const block = result.blocks[bi];
    if (block.kind === 'same') {
      const { head, tail, hidden } = foldOf(block.new.length, bi, last, open.has(bi));
      for (let k = 0; k < head; k++) if (!list.push(line(`${bi}:${k}`, '', <LineText text={block.new[k]} />))) break;
      if (hidden > 0) {
        list.push(
          <div key={`${bi}:fold`} className="border-y-thin border-ink-faint">
            <FoldButton count={hidden} onOpen={() => onOpen(bi)} />
          </div>,
        );
        for (let k = block.new.length - tail; k < block.new.length; k++) {
          if (!list.push(line(`${bi}:${k}`, '', <LineText text={block.new[k]} />))) break;
        }
      }
    } else if (block.detail) {
      // One stream of text with the changes marked in it (a block small enough to compare word by word).
      const content = block.detail.inline.map((p, k) => <Mark key={k} part={p} strike />);
      list.push(line(`${bi}`, '±', content), Math.max(block.removed.length, block.added.length));
    } else {
      for (let k = 0; k < block.removed.length; k++) {
        if (!list.push(line(`${bi}:-${k}`, '-', <WholeLine kind="removed" text={block.removed[k]} strike />, 'bg-tint-red'))) break;
      }
      for (let k = 0; k < block.added.length; k++) {
        if (!list.push(line(`${bi}:+${k}`, '+', <WholeLine kind="added" text={block.added[k]} />, 'bg-tint-green'))) break;
      }
    }
  }

  return (
    <>
      <div className="wd-text-code overflow-x-auto whitespace-pre-wrap break-words rounded-swash border border-field-line bg-surface px-2 py-1 text-ink">
        {list.rows}
      </div>
      {list.truncated && <p className="wd-text-caption mt-1 text-ink-muted">{t.rowLimit(MAX_ROWS)}</p>}
    </>
  );
}

/** The comparison, in columns or inline; long unchanged runs fold, and a fold opens on a click. */
const DiffView = memo(function DiffView({ result, view }: { result: Compared; view: View }) {
  // Keyed by the run: a new comparison starts with every fold closed.
  const [open, setOpen] = useState<ReadonlySet<number>>(() => new Set());
  const onOpen = (block: number) => setOpen((s) => new Set(s).add(block));
  return view === 'split' ? <SplitDiff result={result} open={open} onOpen={onOpen} /> : <InlineDiff result={result} open={open} onOpen={onOpen} />;
});

/** "Copy unified diff": the patch is made on the click, from the texts the result shows. */
function CopyPatchButton({ input, disabled }: { input: DiffInput | undefined; disabled: boolean }) {
  const t = S.tool.textDiff;
  const patch = () => {
    const text = input ? unifiedDiff(input.a, input.b, PATCH_TIMEOUT_MS) : null;
    if (input && text === null) toast({ title: t.patchFailed, description: t.patchFailedDetail, variant: 'error' });
    return text;
  };
  return <CopyButton text={patch} label={t.copyPatch} title={t.copyPatchTitle} disabled={disabled || !input} />;
}

/**
 * Text Comparer: an original and a changed text compared by line, word or character (in a worker, with a time limit),
 * shown side by side or inline, with a summary and the changes as a unified diff to copy.
 */
export default function TextDiffTool() {
  const t = S.tool.textDiff;
  const [state, patch] = useToolState('textDiff', DEFAULTS, PERSIST, CHOICES);
  const { a, b, granularity, ignoreWhitespace, ignoreCase } = state;
  const { outcome, run, slow } = useDiffRun({ a, b, options: { granularity, ignoreWhitespace, ignoreCase } });
  const resultId = useId();

  const hasInput = !!(a || b);
  const shown = hasInput ? outcome : null;
  const result = shown?.result.ok ? shown.result : null;
  const same = !!result && result.added === 0 && result.removed === 0;

  let summary: ReactNode = null;
  if (result) summary = same ? (result.identical ? t.identical : t.sameIgnoring) : t.summary(result.added, result.removed);

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={t.granularity}
          value={granularity}
          options={[
            { value: 'line', label: t.lines },
            { value: 'word', label: t.words },
            { value: 'char', label: t.chars },
          ]}
          onChange={(value) => patch({ granularity: value })}
        />
        <Choice
          label={t.view}
          value={state.view}
          options={[
            { value: 'split', label: t.split },
            { value: 'inline', label: t.inline },
          ]}
          onChange={(view) => patch({ view })}
        />
        <Toggle label={t.ignoreWhitespace} checked={ignoreWhitespace} onChange={(value) => patch({ ignoreWhitespace: value })} />
        <Toggle label={t.ignoreCase} checked={ignoreCase} onChange={(value) => patch({ ignoreCase: value })} />
      </OptionBar>
      <Panes>
        <TextPane
          label={t.original}
          value={a}
          onChange={(text) => patch({ a: text })}
          placeholder={t.placeholderOriginal}
          sample={SAMPLE_A}
          wrap={false}
          rows={10}
          actions={
            <PaneButton disabled={!hasInput} onClick={() => patch({ a: b, b: a })}>
              {t.swap}
            </PaneButton>
          }
        />
        <TextPane label={t.changed} value={b} onChange={(text) => patch({ b: text })} placeholder={t.placeholderChanged} sample={SAMPLE_B} wrap={false} rows={10} />
      </Panes>

      <section aria-labelledby={resultId} className="flex flex-col">
        <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
          <h3 id={resultId} className="field-label mb-0">
            {t.result}
          </h3>
          <span role="status" className="wd-text-pencil-note text-ink-muted">
            {slow && hasInput ? t.comparing : summary}
          </span>
          <div className="ml-auto flex flex-wrap items-center">
            <CopyPatchButton input={result ? shown?.input : undefined} disabled={!result || !!result.identical} />
          </div>
        </div>
        {!hasInput && <p className="wd-text-body text-ink-muted">{t.nothing}</p>}
        {shown && !shown.result.ok && (
          <div role="alert">
            <p className="wd-text-caption text-danger">{t.gaveUp(shown.limit / 1000)}</p>
            <p className="wd-text-caption text-ink-muted">{t.gaveUpHint}</p>
          </div>
        )}
        {result && !same && (
          <>
            <DiffView key={run} result={result} view={state.view} />
            {result.coarse && <p className="wd-text-caption mt-1 text-ink-muted">{t.coarse}</p>}
          </>
        )}
      </section>
    </div>
  );
}
