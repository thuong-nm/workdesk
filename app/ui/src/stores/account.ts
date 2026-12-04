// Account & sync state (docs/ipc.md → Account & sync). Sign-in runs in the system browser; the UI never sees a
// token. `workdesk://sync-status` feeds `sync`; `workdesk://profile-changed` calls `load()` again (App.tsx).
import { create } from 'zustand';
import { api, errorMessage, toApiError, type AccountStatus, type AccountUser, type LocalSummary, type SyncStatus } from '@/lib/api';
import { S } from '@/lib/strings';
import { toastError } from './toasts';

/**
 * idle → waiting (browser open) → idle (signed in, cancelled, failed)
 *                               → askImport → finishing → idle
 */
export type SignInPhase = 'idle' | 'waiting' | 'cancelling' | 'askImport' | 'finishing';

interface AccountState {
  /** null = not loaded yet. */
  status: AccountStatus | null;
  statusError: string | null;
  sync: SyncStatus | null;
  /** The server address typed in Settings; null = `status.serverUrl`. */
  serverDraft: string | null;
  phase: SignInPhase;
  /** The question asked after `askImport`. */
  ask: { user: AccountUser; localSummary: LocalSummary } | null;
  signInError: string | null;
  /** "Sync now" was clicked and the command has not returned yet. */
  syncRequested: boolean;

  load: () => Promise<void>;
  refreshSync: () => Promise<void>;
  setSync: (sync: SyncStatus) => void;
  setServerDraft: (url: string) => void;
  signIn: (serverUrl: string) => Promise<void>;
  cancelSignIn: () => Promise<void>;
  finishSignIn: (importLocal: boolean) => Promise<void>;
  /** Resolves true once signed out. */
  signOut: () => Promise<boolean>;
  syncNow: () => Promise<void>;
  /** Uploads a picture (`data:` URL), or with `null` goes back to the Google picture (D121). Resolves true when done. */
  setAvatar: (avatar: string | null) => Promise<boolean>;
}

// Latest-wins counters: a slow answer never overwrites a newer one (or an event).
let statusReq = 0;
let syncReq = 0;
let attempt = 0;

export const useAccount = create<AccountState>((set, get) => {
  const setStatus = (status: AccountStatus) => {
    statusReq++;
    set({ status, statusError: null });
  };

  return {
    status: null,
    statusError: null,
    sync: null,
    serverDraft: null,
    phase: 'idle',
    ask: null,
    signInError: null,
    syncRequested: false,

    load: async () => {
      const req = ++statusReq;
      void get().refreshSync();
      try {
        const status = await api.accountStatus();
        if (req === statusReq) set({ status, statusError: null });
      } catch (e) {
        if (req === statusReq) set({ statusError: errorMessage(e) });
      }
    },

    refreshSync: async () => {
      const req = ++syncReq;
      try {
        const sync = await api.syncStatus();
        if (req === syncReq) set({ sync });
      } catch {
        // The next `workdesk://sync-status` event brings it.
      }
    },

    setSync: (sync) => {
      syncReq++;
      set({ sync });
    },

    setServerDraft: (url) => set({ serverDraft: url }),

    signIn: async (serverUrl) => {
      if (get().phase !== 'idle') return;
      const mine = ++attempt;
      set({ phase: 'waiting', signInError: null, ask: null });
      try {
        const result = await api.accountSignInGoogle(serverUrl);
        if (result.kind === 'signedIn') {
          setStatus(result.status);
          if (mine === attempt) set({ phase: 'idle' });
          void get().refreshSync();
        } else if (mine === attempt) {
          set({ phase: 'askImport', ask: { user: result.user, localSummary: result.localSummary } });
        }
      } catch (e) {
        if (mine !== attempt) return;
        const err = toApiError(e);
        set({ phase: 'idle', signInError: err.code === 'cancelled' ? null : err.message || S.account.signInFailed });
      }
    },

    cancelSignIn: async () => {
      if (get().phase !== 'waiting') return;
      const mine = attempt;
      set({ phase: 'cancelling' });
      try {
        await api.accountCancelSignIn();
        // The waiting sign-in rejects with `cancelled`; don't hang on "Cancelling…" if it already settled.
        if (mine === attempt && get().phase === 'cancelling') set({ phase: 'idle' });
      } catch (e) {
        if (get().phase === 'cancelling') set({ phase: 'waiting' });
        toastError(S.account.cancelFailed, e);
      }
    },

    finishSignIn: async (importLocal) => {
      if (get().phase !== 'askImport') return;
      set({ phase: 'finishing' });
      try {
        setStatus(await api.accountFinishSignIn(importLocal));
        set({ phase: 'idle', ask: null });
        void get().refreshSync();
      } catch (e) {
        // Back to the start: signing in again asks the same question.
        set({ phase: 'idle', ask: null, signInError: errorMessage(e) || S.account.signInFailed });
      }
    },

    signOut: async () => {
      try {
        setStatus(await api.accountSignOut());
        set({ signInError: null });
        void get().refreshSync();
        return true;
      } catch (e) {
        toastError(S.account.signOutFailed, e);
        return false;
      }
    },

    setAvatar: async (avatar) => {
      try {
        setStatus(avatar ? await api.accountSetAvatar(avatar) : await api.accountRemoveAvatar());
        // Members see it once it has synced.
        void get().syncNow();
        return true;
      } catch (e) {
        toastError(S.account.pictureFailed, e);
        return false;
      }
    },

    syncNow: async () => {
      if (get().syncRequested) return;
      set({ syncRequested: true });
      try {
        await api.syncNow();
        void get().refreshSync();
      } catch (e) {
        toastError(S.account.syncFailed, e);
      } finally {
        set({ syncRequested: false });
      }
    },
  };
});
