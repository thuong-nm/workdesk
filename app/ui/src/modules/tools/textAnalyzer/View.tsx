import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { Select } from '@/components/ui/Field';
import { OptionBar, Panes } from '../components/Options';
import { IconPaneButton, TextPane } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { textStats, transformText, TRANSFORMS, type TextStats, type Transform } from './logic';

const DEFAULTS = { input: '', transform: 'upper' as Transform };
const PERSIST = ['transform'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { transform: TRANSFORMS };

const IDENTIFIER_CASES: readonly Transform[] = ['camel', 'pascal', 'snake', 'constant', 'kebab'];
/** The transformations as the select groups them. */
const GROUPS: readonly { id: 'case' | 'identifiers' | 'accents' | 'lines'; items: readonly Transform[] }[] = [
  { id: 'case', items: ['upper', 'lower', 'title', 'sentence'] },
  { id: 'identifiers', items: IDENTIFIER_CASES },
  { id: 'accents', items: ['removeAccents', 'slug'] },
  { id: 'lines', items: ['sortAz', 'sortZa', 'reverse', 'dedupe', 'removeEmpty', 'trimLines'] },
];
const STATS: readonly (keyof TextStats)[] = ['characters', 'charactersNoSpaces', 'words', 'lines', 'sentences', 'paragraphs', 'bytes'];

const SAMPLE =
  'Workdesk giúp bạn sắp xếp công việc. Mỗi thẻ là một việc cần làm!\n\nuser id\nXMLHttpRequest\nTên khách hàng\nuser id\n';

/** Analyzer & Utilities: counts of the text, and one transformation of it (case, code names, accents, lines). */
export default function TextAnalyzerTool() {
  const t = S.tool.textAnalyzer;
  const [state, patch] = useToolState('textAnalyzer', DEFAULTS, PERSIST, CHOICES);
  // A remembered choice this version no longer has falls back to the first one.
  const kind: Transform = state.transform;
  const input = useDeferredValue(state.input);
  const locale = dateLocale();
  const stats = useMemo(() => textStats(input, locale), [input, locale]);
  const output = useMemo(() => transformText(input, kind, locale), [input, kind, locale]);
  const number = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const hint =
    kind === 'slug' ? t.hints.slug : kind === 'dedupe' ? t.hints.dedupe : IDENTIFIER_CASES.includes(kind) ? t.hints.identifiers : undefined;

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <div className="flex items-center gap-2">
          <span aria-hidden className="wd-text-pencil-note text-ink-muted">
            {t.transform}
          </span>
          <Select aria-label={t.transform} value={kind} onChange={(e) => patch({ transform: e.target.value as Transform })} className="w-64">
            {GROUPS.map((group) => (
              <optgroup key={group.id} label={t.groups[group.id]}>
                {group.items.map((item) => (
                  <option key={item} value={item}>
                    {t.transforms[item]}
                  </option>
                ))}
              </optgroup>
            ))}
          </Select>
        </div>
      </OptionBar>
      <dl role="group" aria-label={t.stats} className="flex flex-wrap gap-x-8 gap-y-3 rounded-sketch-2 bg-surface-sunken px-4 py-3">
        {STATS.map((key) => (
          <div key={key} className="flex flex-col">
            <dt className="wd-text-pencil-note text-ink-muted">{t[key]}</dt>
            <dd className="wd-text-section-title tabular-nums text-ink">{number.format(stats[key])}</dd>
          </div>
        ))}
      </dl>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={t.placeholder}
          sample={SAMPLE}
          mono={false}
        />
        <TextPane
          label={S.tools.output}
          value={output}
          mono={false}
          hint={hint}
          actions={<IconPaneButton icon="undo" label={S.tools.swap} disabled={!output} onClick={() => patch({ input: output })} />}
        />
      </Panes>
    </div>
  );
}
