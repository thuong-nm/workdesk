import { create } from 'zustand';
import { api } from '@/lib/api';
import { applyLocale, LOCALES, matchLocale, type Locale } from '@/lib/i18n';

/**
 * Language preference: `system` follows the computer's languages, English when Workdesk has none of them. Like the
 * theme it belongs to this computer, not to an account (signing in or out must not change it), so it lives in the
 * webview's localStorage instead of the per-account settings table.
 */
export type LocalePref = 'system' | Locale;

export const LOCALE_PREFS: LocalePref[] = ['system', ...LOCALES];
export const LOCALE_STORAGE_KEY = 'workdesk.locale';

const isLocale = (value: string | null): value is Locale => LOCALES.some((l) => l === value);

export function readLocalePref(): LocalePref {
  try {
    const value = window.localStorage.getItem(LOCALE_STORAGE_KEY);
    if (isLocale(value)) return value;
  } catch {
    // Storage unavailable: follow the system.
  }
  return 'system';
}

function storeLocalePref(pref: LocalePref) {
  try {
    if (pref === 'system') window.localStorage.removeItem(LOCALE_STORAGE_KEY);
    else window.localStorage.setItem(LOCALE_STORAGE_KEY, pref);
  } catch {
    // Not saved: the choice still applies until the app closes.
  }
}

const systemLanguages = (): readonly string[] =>
  navigator.languages?.length ? navigator.languages : navigator.language ? [navigator.language] : [];

export const localeFor = (pref: LocalePref, languages: readonly string[]): Locale =>
  pref === 'system' ? matchLocale(languages) : pref;

/**
 * The text behind `S`, `<html lang>` (screen readers; the system font picked for Chinese characters), and the language
 * of the system notifications Rust shows.
 */
function apply(locale: Locale) {
  applyLocale(locale);
  document.documentElement.lang = locale;
  // Fails in the browser preview before its mock backend is installed: nothing to tell then.
  api.appSetLocale(locale).catch(() => {});
}

interface LocaleState {
  pref: LocalePref;
  /** The language in use. The app shell is keyed on it, so a change renders everything again (main.tsx). */
  locale: Locale;
  setPref: (pref: LocalePref) => void;
  /** Re-resolve `system` (the computer's languages changed). */
  refresh: () => void;
}

export const useLocale = create<LocaleState>((set, get) => ({
  pref: 'system',
  locale: 'en',
  setPref: (pref) => {
    storeLocalePref(pref);
    const locale = localeFor(pref, systemLanguages());
    apply(locale);
    set({ pref, locale });
  },
  refresh: () => {
    const locale = localeFor(get().pref, systemLanguages());
    if (locale === get().locale) return;
    apply(locale);
    set({ locale });
  },
}));

/** Reads the saved preference and switches the text before the first render. Call once at boot. */
export function initLocale() {
  const pref = readLocalePref();
  const locale = localeFor(pref, systemLanguages());
  apply(locale);
  useLocale.setState({ pref, locale });
  window.addEventListener('languagechange', () => useLocale.getState().refresh());
}
