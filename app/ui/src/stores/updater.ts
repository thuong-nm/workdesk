// Auto-update client (same approach as Rocketly): first automatic check ~10 s after start, then every 6 h while
// "Update automatically" is on and the build supports it; download + verify in the background; then ASK before
// restarting (UpdateBanner). Manual checks report "up to date" and errors; automatic ones fail quietly.
import { create } from 'zustand';
import { api, errorMessage, type UpdateInfo, type UpdateProgress, type UpdateSupport } from '@/lib/api';
import { S } from '@/lib/strings';
import { toast } from './toasts';

export const FIRST_CHECK_DELAY_MS = 10_000;
export const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

export type UpdatePhase = 'idle' | 'checking' | 'upToDate' | 'downloading' | 'ready' | 'installing' | 'error';

interface UpdaterState {
  support: UpdateSupport | null;
  phase: UpdatePhase;
  info: UpdateInfo | null;
  progress: UpdateProgress | null;
  error: string | null;
  checkedAt: number | null;
  /** Version the user postponed with "Later" (banner hidden until the next launch). */
  postponed: string | null;
  loadSupport: () => Promise<UpdateSupport | null>;
  check: (opts?: { manual?: boolean }) => Promise<void>;
  install: () => Promise<void>;
  later: () => void;
}

export const useUpdater = create<UpdaterState>((set, get) => ({
  support: null,
  phase: 'idle',
  info: null,
  progress: null,
  error: null,
  checkedAt: null,
  postponed: null,

  loadSupport: async () => {
    try {
      const support = await api.updateSupport();
      set({ support });
      return support;
    } catch {
      return null;
    }
  },

  check: async ({ manual = false } = {}) => {
    const { phase, support } = get();
    if (phase === 'checking' || phase === 'downloading' || phase === 'installing') return;
    if (phase === 'ready' && !manual) return;
    if (support && !support.supported) return;
    if (phase === 'ready' && manual) {
      // Already downloaded: just bring the question back.
      set({ postponed: null });
      return;
    }
    set({ phase: 'checking', error: null });
    try {
      const info = await api.updateCheck();
      if (!info) {
        set({ phase: 'upToDate', info: null, checkedAt: Date.now() });
        return;
      }
      set({ phase: 'downloading', info, progress: null, checkedAt: Date.now() });
      await api.updateDownload((progress) => set({ progress }));
      set({ phase: 'ready', postponed: manual ? null : get().postponed });
    } catch (e) {
      set({ phase: 'error', error: errorMessage(e), checkedAt: Date.now() });
      if (manual) toast({ title: S.update.failed, description: errorMessage(e), variant: 'error' });
    }
  },

  install: async () => {
    if (get().phase !== 'ready') return;
    set({ phase: 'installing', error: null });
    try {
      await api.updateInstall(); // restarts the app on success
    } catch (e) {
      set({ phase: 'ready', error: errorMessage(e) });
      toast({ title: S.update.installFailed, description: errorMessage(e), variant: 'error' });
    }
  },

  later: () => set((s) => ({ postponed: s.info?.version ?? null })),
}));
