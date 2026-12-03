import { useEffect, useRef, type KeyboardEvent } from 'react';
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { LOCALE_NAMES } from '@/lib/i18n';
import { LOCALE_PREFS, useLocale, type LocalePref } from '@/stores/locale';
import { radioKeyTarget } from './radioKeys';

/** Settings → Appearance → Language: System, then each language named in itself. */
export function LanguageSection() {
  const pref = useLocale((s) => s.pref);
  const setPref = useLocale((s) => s.setPref);
  const refs = useRef<Partial<Record<LocalePref, HTMLButtonElement | null>>>({});

  // A language switch renders the whole app again (main.tsx): the radio that had the focus is gone, so the focus fell
  // back to the page. Put it on the radio drawn in the new language. Opening the tab normally leaves the focus on the
  // tab, which this doesn't take.
  useEffect(() => {
    if (document.activeElement === document.body) refs.current[useLocale.getState().pref]?.focus();
  }, []);

  const choose = (next: LocalePref) => {
    setPref(next);
    // Same language (e.g. System → the language System already picked): nothing is drawn again, keep the focus here.
    refs.current[next]?.focus();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const target = radioKeyTarget(e, LOCALE_PREFS, pref);
    if (target !== null) choose(target);
  };

  return (
    <div className="flex flex-col gap-4">
      <p id="settings-language-detail" className="wd-text-body text-ink-muted">
        {S.settings.languageDetail}
      </p>
      <div
        role="radiogroup"
        aria-label={S.settings.language}
        aria-describedby="settings-language-detail"
        onKeyDown={onKeyDown}
        className="flex flex-wrap gap-x-4 gap-y-2"
      >
        {LOCALE_PREFS.map((p) => {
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
              lang={p === 'system' ? undefined : p}
              onClick={() => choose(p)}
              className={cn('wd-text-label py-1', checked ? 'text-ink' : 'text-ink-muted hover:text-ink')}
            >
              <span className={cn('rounded-swash px-1', checked && 'bg-highlight-yellow text-on-highlight')}>
                {p === 'system' ? S.settings.languageSystem : LOCALE_NAMES[p]}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
