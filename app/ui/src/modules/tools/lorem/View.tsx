import { useEffect } from 'react';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Choice, clamp, NumberOption, OptionBar, Toggle } from '../components/Options';
import { TextPane } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { lorem, MAX_COUNT, type LoremUnit } from './logic';

/** `text`: the last one made, kept in memory only. */
const DEFAULTS = { count: 3, unit: 'paragraphs' as LoremUnit, classic: true, text: '' };
const PERSIST = ['count', 'unit', 'classic'] as const;

type State = typeof DEFAULTS;

const UNITS: readonly LoremUnit[] = ['words', 'sentences', 'paragraphs'];
const CHOICES: ToolChoices<typeof DEFAULTS> = { unit: UNITS };
/** A remembered unit counts only while it is still one. */
const unitOf = (s: State): LoremUnit => s.unit;

const make = (s: State) => {
  const unit = unitOf(s);
  return lorem({ count: clamp(s.count, 1, MAX_COUNT[unit]), unit, classic: s.classic });
};

/** Lorem Ipsum: placeholder text by words, sentences or paragraphs; a new text on every change. */
export default function LoremTool() {
  const t = S.tool.lorem;
  const [state, patch] = useToolState('lorem', DEFAULTS, PERSIST, CHOICES);
  const unit = unitOf(state);

  // The first visit makes a text, so the tool opens with something to copy.
  const empty = !state.text;
  useEffect(() => {
    if (empty) patch({ text: make(state) });
  }, [empty, patch, state]);

  /** Changes options and makes a new text that follows them. */
  const change = (c: Partial<State>) => patch({ ...c, text: make({ ...state, ...c }) });

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <NumberOption label={t.count} value={state.count} min={1} max={MAX_COUNT[unit]} onChange={(count) => change({ count })} />
        <Choice
          label={t.unit}
          value={unit}
          options={[
            { value: 'words', label: t.words },
            { value: 'sentences', label: t.sentences },
            { value: 'paragraphs', label: t.paragraphs },
          ]}
          onChange={(u) => change({ unit: u, count: clamp(state.count, 1, MAX_COUNT[u]) })}
        />
        <Toggle label={t.classic} checked={state.classic} onChange={(classic) => change({ classic })} />
        <Button variant="primary" size="sm" onClick={() => change({})}>
          {t.generate}
        </Button>
      </OptionBar>
      <TextPane label={t.output} value={state.text} mono={false} rows={16} className="max-w-prose" />
    </div>
  );
}
