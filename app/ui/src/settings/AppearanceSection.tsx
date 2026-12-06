import { useRef, type KeyboardEvent } from 'react';
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { THEME_PREFS, themeFor, useTheme, type ThemePref } from '@/stores/theme';
import { radioKeyTarget } from './radioKeys';

/** One column of the miniature board: a highlighter swash for the name, then cards. */
function MiniColumn({ cards, mark }: { cards: number; mark: string }) {
  return (
    <span className="flex flex-1 flex-col gap-1h rounded-sketch-2 bg-surface-sunken p-1h">
      <span className={cn('block h-1h w-8 rounded-swash', mark)} />
      {Array.from({ length: cards }, (_, i) => (
        <span key={i} className="block h-4 rounded-sketch-1 border-thin border-line bg-surface shadow-sketch-press" />
      ))}
    </span>
  );
}

/** The board in miniature, drawn with whatever theme its container carries (`data-theme`). */
function MiniBoard() {
  return (
    <span className="dot-grid flex h-24 w-40 shrink-0">
      <span className="block w-5 shrink-0 border-r-thin border-line bg-surface-sunken" />
      <span className="flex flex-1 gap-2 p-2">
        <MiniColumn cards={2} mark="bg-highlight-blue" />
        <MiniColumn cards={1} mark="bg-highlight-green" />
      </span>
    </span>
  );
}

function Preview({ pref }: { pref: ThemePref }) {
  if (pref === 'system') {
    // Left half paper, right half night: one board split down the middle.
    return (
      <span className="flex h-24 w-40">
        <span data-theme="paper" className="flex w-1/2 overflow-hidden">
          <MiniBoard />
        </span>
        <span data-theme="night" className="flex w-1/2 justify-end overflow-hidden">
          <MiniBoard />
        </span>
      </span>
    );
  }
  return (
    <span data-theme={themeFor(pref, false)} className="flex">
      <MiniBoard />
    </span>
  );
}

/** Settings → Appearance: System / Light / Dark and the other themes, each shown as a small board in that theme. */
export function AppearanceSection() {
  const pref = useTheme((s) => s.pref);
  const setPref = useTheme((s) => s.setPref);
  const refs = useRef<Partial<Record<ThemePref, HTMLButtonElement | null>>>({});

  const onKeyDown = (e: KeyboardEvent) => {
    const target = radioKeyTarget(e, THEME_PREFS, pref);
    if (target === null) return;
    setPref(target);
    refs.current[target]?.focus();
  };

  return (
    <div className="flex flex-col gap-4">
      <p id="settings-theme-detail" className="wd-text-body text-ink-muted">
        {S.settings.themeDetail}
      </p>
      <div role="radiogroup" aria-label={S.settings.theme} aria-describedby="settings-theme-detail" onKeyDown={onKeyDown} className="flex flex-wrap gap-6">
        {THEME_PREFS.map((p) => {
          const checked = p === pref;
          return (
            <button
              key={p}
              ref={(el) => {
                refs.current[p] = el;
              }}
              type="button"
              role="radio"
              aria-checked={checked}
              tabIndex={checked ? 0 : -1}
              onClick={() => setPref(p)}
              className="group flex flex-col items-center gap-2"
            >
              <span
                aria-hidden
                className={cn(
                  'box-content block overflow-hidden rounded-sketch-1 border',
                  checked ? 'border-ink shadow-sketch' : 'border-ink-muted group-hover:border-ink',
                )}
              >
                <Preview pref={p} />
              </span>
              <span className={cn('wd-text-label rounded-swash px-1', checked ? 'bg-accent text-on-highlight' : 'text-ink-muted group-hover:text-ink')}>
                {S.settings.themes[p]}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
