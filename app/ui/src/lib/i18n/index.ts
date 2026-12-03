// The languages of the UI. English (`lib/strings.ts`) is the source; every translation has exactly its shape, so a
// missing string, an extra one or a different signature fails the typecheck. `stores/locale.ts` decides which
// language is in use; this file swaps the text behind `S`.
import { en, S, type Strings } from '@/lib/strings';
import { vi } from './vi';
import { zh } from './zh';

/** BCP 47 tags (also what `<html lang>` gets). */
export type Locale = 'en' | 'vi' | 'zh-CN';
export const LOCALES: Locale[] = ['en', 'vi', 'zh-CN'];

const TEXT: Record<Locale, Strings> = { en, vi, 'zh-CN': zh };

/** Each language named in itself: the picker shows them the same way whatever the language in use. */
export const LOCALE_NAMES: Record<Locale, string> = { en: 'English', vi: 'Tiếng Việt', 'zh-CN': '简体中文' };

/**
 * The language to use for tags in order of preference (`navigator.languages`): the first tag whose language
 * Workdesk has wins (any Chinese → Simplified Chinese); none → English.
 */
export function matchLocale(tags: readonly string[]): Locale {
  for (const tag of tags) {
    const language = tag.toLowerCase().split(/[-_]/)[0];
    if (language === 'en') return 'en';
    if (language === 'vi') return 'vi';
    if (language === 'zh') return 'zh-CN';
  }
  return 'en';
}

let current: Locale = 'en';

/** Puts `locale`'s text behind `S`. What is already on screen changes when it renders again. */
export function applyLocale(locale: Locale) {
  current = locale;
  Object.assign(S, TEXT[locale]);
}

/**
 * The locale for `Intl` date formatting. English keeps what it did before there were translations (the computer's
 * regional format); a translation formats dates in its own language.
 */
export const dateLocale = (): string | undefined => (current === 'en' ? undefined : current);
