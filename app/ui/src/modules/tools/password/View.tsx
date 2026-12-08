import { useEffect } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { clamp, NumberOption, OptionBar, Toggle } from '../components/Options';
import { TextPane } from '../components/TextPane';
import { useToolState } from '../store';
import { chosenSets, entropyBits, generatePasswords, MAX_LENGTH, MIN_LENGTH, strength, type PasswordOptions, type Strength } from './logic';

const NO_PASSWORDS: string[] = [];
/** `passwords` live only in memory, like everything a tool shows; only the options are remembered. */
const DEFAULTS = { length: 20, count: 1, lower: true, upper: true, digits: true, symbols: true, noLookAlikes: false, passwords: NO_PASSWORDS };
const PERSIST = ['length', 'count', 'lower', 'upper', 'digits', 'symbols', 'noLookAlikes'] as const;

type State = typeof DEFAULTS;

const BADGE: Record<Strength, string> = {
  weak: 'bg-highlight-red',
  fair: 'bg-highlight-yellow',
  strong: 'bg-highlight-green',
  veryStrong: 'bg-highlight-green',
};

const optionsOf = (s: State): PasswordOptions => ({
  length: clamp(s.length, MIN_LENGTH, MAX_LENGTH),
  sets: { lower: s.lower, upper: s.upper, digits: s.digits, symbols: s.symbols },
  noLookAlikes: s.noLookAlikes,
});

const make = (s: State): string[] => {
  const options = optionsOf(s);
  return chosenSets(options).length === 0 ? NO_PASSWORDS : generatePasswords(options, clamp(s.count, 1, 100));
};

/** Password: random passwords from the chosen kinds of character, with their entropy; a new batch on every change. */
export default function PasswordTool() {
  const t = S.tool.password;
  const [state, patch] = useToolState('password', DEFAULTS, PERSIST);
  const options = optionsOf(state);
  const usable = chosenSets(options).length > 0;
  const bits = entropyBits(options);
  const level = strength(bits);

  // The first visit makes a batch, so the tool opens with something to copy.
  const empty = state.passwords.length === 0;
  useEffect(() => {
    if (empty && usable) patch({ passwords: make(state) });
  }, [empty, usable, patch, state]);

  /** Changes options and makes new passwords that follow them. */
  const change = (c: Partial<State>) => patch({ ...c, passwords: make({ ...state, ...c }) });

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <NumberOption label={t.length} value={state.length} min={MIN_LENGTH} max={MAX_LENGTH} onChange={(length) => change({ length })} />
        <NumberOption label={t.count} value={state.count} min={1} max={100} onChange={(count) => change({ count })} />
      </OptionBar>
      <OptionBar>
        <Toggle label={t.lower} checked={state.lower} onChange={(lower) => change({ lower })} />
        <Toggle label={t.upper} checked={state.upper} onChange={(upper) => change({ upper })} />
        <Toggle label={t.digits} checked={state.digits} onChange={(digits) => change({ digits })} />
        <Toggle label={t.symbols} checked={state.symbols} onChange={(symbols) => change({ symbols })} />
        <Toggle label={t.noLookAlikes} checked={state.noLookAlikes} onChange={(noLookAlikes) => change({ noLookAlikes })} />
      </OptionBar>
      <div className="flex flex-wrap items-center gap-3">
        <Button variant="primary" size="sm" disabled={!usable} onClick={() => change({})}>
          {t.generate}
        </Button>
        {usable && (
          <>
            <span className={cn('wd-text-badge inline-block rounded-swash px-1h py-half text-on-highlight', BADGE[level])}>{t.strengths[level]}</span>
            <span className="wd-text-pencil-note text-ink-muted">{t.entropy(Math.round(bits))}</span>
          </>
        )}
      </div>
      <TextPane
        label={t.output(state.passwords.length)}
        value={state.passwords.join('\n')}
        rows={Math.min(12, Math.max(3, state.passwords.length))}
        wrap={false}
        className="max-w-prose"
        error={usable ? undefined : t.noSets}
        hint={t.hint}
      />
    </div>
  );
}
