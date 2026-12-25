import { create } from 'zustand';
import { api, errorMessage, SETTING_AUTO_TRASH_DAYS, SETTING_AUTO_UPDATE, type AppInfo } from '@/lib/api';
import { S } from '@/lib/strings';
import { toastError } from './toasts';

/**
 * `section`: open Settings on the tab holding that tab or section id (e.g. 'account' from the bell's sync entry).
 * `trash`: everything deleted, from every module (src/trash).
 */
export type View = { kind: 'module'; id: string } | { kind: 'settings'; section?: string } | { kind: 'trash' };

interface AppState {
  view: View;
  /** The Settings tab shown (kept while you visit other modules). */
  settingsTab: string;
  /** App settings we read (`settings_get`); `undefined` = not loaded yet. */
  settings: Record<string, string | null | undefined>;
  info: AppInfo | null;
  infoError: string | null;
  setView: (view: View) => void;
  setSettingsTab: (id: string) => void;
  loadSettings: () => Promise<void>;
  setSetting: (key: string, value: string) => Promise<void>;
  loadInfo: () => Promise<void>;
  /** The app switched database (`workdesk://profile-changed`): re-read settings and app details. */
  reloadForProfile: () => Promise<void>;
}

const KNOWN_SETTINGS = [SETTING_AUTO_UPDATE, SETTING_AUTO_TRASH_DAYS];

export const useApp = create<AppState>((set, get) => ({
  view: { kind: 'module', id: 'board' },
  settingsTab: 'account',
  settings: {},
  info: null,
  infoError: null,
  setView: (view) => set({ view }),
  setSettingsTab: (settingsTab) => set({ settingsTab }),
  loadSettings: async () => {
    const entries = await Promise.all(
      KNOWN_SETTINGS.map(async (k) => [k, await api.settingsGet(k).catch(() => null)] as const),
    );
    set({ settings: { ...get().settings, ...Object.fromEntries(entries) } });
  },
  setSetting: async (key, value) => {
    const before = get().settings[key];
    set({ settings: { ...get().settings, [key]: value } });
    try {
      await api.settingsSet(key, value);
    } catch (e) {
      set({ settings: { ...get().settings, [key]: before } });
      toastError(S.common.settingFailed, e);
    }
  },
  loadInfo: async () => {
    set({ infoError: null });
    try {
      set({ info: await api.appInfo() });
    } catch (e) {
      set({ infoError: errorMessage(e) });
    }
  },
  reloadForProfile: async () => {
    // `info.dbPath` names the previous database: drop it (Settings reloads it when shown).
    set({ info: null, infoError: null });
    await get().loadSettings();
  },
}));

/** Boolean setting; `"true"`/`"false"`, missing = `fallback`. */
export function settingBool(value: string | null | undefined, fallback: boolean): boolean {
  if (value === 'true') return true;
  if (value === 'false') return false;
  return fallback;
}

export const useAutoUpdate = () => useApp((s) => settingBool(s.settings[SETTING_AUTO_UPDATE], true));
