import { create } from 'zustand';
import { getCurrentWindow } from '@tauri-apps/api/window';

/**
 * Theme preference: `system` follows the computer's light/dark setting. It belongs to this computer, not to an
 * account, so it lives in the webview's localStorage (read before the first paint by public/theme-boot.js — keep
 * the key and the logic there in step with this file) instead of the per-account settings table.
 */
export type ThemePref = 'system' | 'light' | 'dark';
/** Theme names in CSS (`<html data-theme>`, src/styles/themes.css). */
export type ThemeName = 'paper' | 'night';

export const THEME_PREFS: ThemePref[] = ['system', 'light', 'dark'];
export const THEME_STORAGE_KEY = 'workdesk.theme';
const DARK_QUERY = '(prefers-color-scheme: dark)';

export function readThemePref(): ThemePref {
  try {
    const value = window.localStorage.getItem(THEME_STORAGE_KEY);
    if (value === 'light' || value === 'dark') return value;
  } catch {
    // Storage unavailable: follow the system.
  }
  return 'system';
}

function storeThemePref(pref: ThemePref) {
  try {
    if (pref === 'system') window.localStorage.removeItem(THEME_STORAGE_KEY);
    else window.localStorage.setItem(THEME_STORAGE_KEY, pref);
  } catch {
    // Not saved: the choice still applies until the app closes.
  }
}

export const themeFor = (pref: ThemePref, systemDark: boolean): ThemeName =>
  pref === 'dark' || (pref === 'system' && systemDark) ? 'night' : 'paper';

const darkQuery = () => (typeof window.matchMedia === 'function' ? window.matchMedia(DARK_QUERY) : null);

/**
 * The native window follows too (Windows title bar; the whole app on macOS / Linux). On Windows this also sets the
 * webview's prefers-color-scheme, so `system` goes back to `null` rather than to a fixed value.
 */
function setWindowTheme(pref: ThemePref) {
  if (!('__TAURI_INTERNALS__' in window)) return;
  try {
    void getCurrentWindow()
      .setTheme(pref === 'system' ? null : pref)
      .catch(() => {});
  } catch {
    // Not inside a Tauri window.
  }
}

interface ThemeState {
  pref: ThemePref;
  theme: ThemeName;
  setPref: (pref: ThemePref) => void;
  /** Re-resolve `system` (the computer switched between light and dark). */
  refresh: () => void;
}

export const useTheme = create<ThemeState>((set, get) => ({
  pref: 'system',
  theme: 'paper',
  setPref: (pref) => {
    storeThemePref(pref);
    setWindowTheme(pref);
    set({ pref, theme: themeFor(pref, !!darkQuery()?.matches) });
  },
  refresh: () => set({ theme: themeFor(get().pref, !!darkQuery()?.matches) }),
}));

/** Reads the saved preference, keeps `<html data-theme>` in step and follows the system setting. Call once at boot. */
export function initTheme() {
  const pref = readThemePref();
  useTheme.setState({ pref, theme: themeFor(pref, !!darkQuery()?.matches) });
  const apply = (theme: ThemeName) => {
    document.documentElement.dataset.theme = theme;
  };
  apply(useTheme.getState().theme);
  useTheme.subscribe((s, prev) => {
    if (s.theme !== prev.theme) apply(s.theme);
  });
  darkQuery()?.addEventListener?.('change', () => useTheme.getState().refresh());
  if (pref !== 'system') setWindowTheme(pref);
}
