import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { ViewTab } from '@/components/ui/ViewTab';
import { Choice, OptionBar, Panes, Toggle } from '../components/Options';
import { TextPane } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { compareLists, sortItems, type ResultKind } from './logic';

type Order = 'input' | 'az';

const DEFAULTS = { a: '', b: '', ignoreCase: false, trim: true, ignoreEmpty: true, order: 'input' as Order, show: 'both' as ResultKind };
const PERSIST = ['ignoreCase', 'trim', 'ignoreEmpty', 'order'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { order: ['input', 'az'] };
const KINDS: readonly ResultKind[] = ['both', 'onlyA', 'onlyB', 'either'];

const SAMPLE_A = 'Hà Nội\nĐà Nẵng\nHuế\nHải Phòng\nCần Thơ\nHà Nội';
const SAMPLE_B = 'Huế\nhải phòng\nNha Trang\n  Đà Lạt\nCần Thơ\n';

/** List Comparer: two lists, one item per line; what is in both, only in A, only in B or in either, each item once. */
export default function ListCompareTool() {
  const t = S.tool.listCompare;
  const [state, patch] = useToolState('listCompare', DEFAULTS, PERSIST, CHOICES);
  const a = useDeferredValue(state.a);
  const b = useDeferredValue(state.b);
  const { ignoreCase, trim, ignoreEmpty } = state;
  const result = useMemo(() => compareLists(a, b, { ignoreCase, trim, ignoreEmpty }), [a, b, ignoreCase, trim, ignoreEmpty]);
  const items = result[state.show];
  const locale = dateLocale();
  const output = useMemo(() => (state.order === 'az' ? sortItems(items, locale) : items).join('\n'), [items, state.order, locale]);
  const hasInput = result.a.total + result.b.total > 0;

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Toggle label={t.ignoreCase} checked={state.ignoreCase} onChange={(v) => patch({ ignoreCase: v })} />
        <Toggle label={t.trim} checked={state.trim} onChange={(v) => patch({ trim: v })} />
        <Toggle label={t.ignoreEmpty} checked={state.ignoreEmpty} onChange={(v) => patch({ ignoreEmpty: v })} />
        <Choice
          label={t.order}
          value={state.order}
          options={[
            { value: 'input', label: t.asInLists },
            { value: 'az', label: t.az },
          ]}
          onChange={(order) => patch({ order })}
        />
      </OptionBar>
      <Panes>
        <TextPane
          label={t.listA}
          value={state.a}
          onChange={(text) => patch({ a: text })}
          placeholder={t.placeholder}
          sample={SAMPLE_A}
          hint={result.a.total > 0 ? t.itemCount(result.a.total, result.a.items.size) : undefined}
        />
        <TextPane
          label={t.listB}
          value={state.b}
          onChange={(text) => patch({ b: text })}
          placeholder={t.placeholder}
          sample={SAMPLE_B}
          hint={result.b.total > 0 ? t.itemCount(result.b.total, result.b.items.size) : undefined}
        />
      </Panes>
      {/* The four results as tabs, each with its count; they wrap on a narrow window. */}
      <div role="group" aria-label={t.show} className="flex flex-wrap items-center gap-1">
        <span aria-hidden className="wd-text-pencil-note mr-1 text-ink-muted">
          {t.show}
        </span>
        {KINDS.map((kind) => (
          <ViewTab key={kind} active={state.show === kind} onClick={() => patch({ show: kind })}>
            {t[kind](result[kind].length)}
          </ViewTab>
        ))}
      </div>
      <TextPane
        label={t.result}
        value={output}
        hint={hasInput ? (items.length === 0 ? t.empty[state.show] : t.resultHint) : undefined}
      />
    </div>
  );
}
