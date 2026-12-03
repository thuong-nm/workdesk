// The notification bell's own state: the panel, the tasks coming due and the read marks. The rest of what it lists
// lives in other stores and is only read here: invitations (stores/projects.ts), the downloaded update
// (stores/updater.ts), the sync state (stores/account.ts). What counts as new is in ./feed.ts.
import { useMemo } from 'react';
import { create } from 'zustand';
import { api, errorMessage, type AccountStatus, type DueTask, type Invitation } from '@/lib/api';
import { S } from '@/lib/strings';
import { useNow } from '@/lib/syncStatus';
import { useAccount } from '@/stores/account';
import { useApp } from '@/stores/app';
import { currentProject, useProjects } from '@/stores/projects';
import { toast } from '@/stores/toasts';
import { useUpdater } from '@/stores/updater';
import { useBoard } from '@/modules/board/store';
import { buildFeed, syncProblem, type Feed, type FeedInput, type NotificationTab } from './feed';
import { compareVersions, RELEASE_NOTES } from './releaseNotes';
import { EMPTY_READ, dueKey, invitationKey, loadAppMark, loadProfileRead, saveAppMark, saveProfileRead, type ProfileRead } from './readState';

type Status = 'idle' | 'loading' | 'ready' | 'error';

interface NotificationsState {
  open: boolean;
  tab: NotificationTab;
  /** Tabs shown since the panel opened: what they list counts as read when it closes (invitations excepted). */
  viewed: NotificationTab[];
  /** Overdue, today's and tomorrow's tasks of every board (`notifications_due`). */
  due: DueTask[];
  dueStatus: Status;
  dueError: string | null;
  /** This app's version (release notes newer than it are not shown). */
  version: string | null;
  /** Whose read marks `read` holds ("local", or "account:<user id>"); null until the account status is known. */
  profile: string | null;
  read: ProfileRead;
  /** Newest release-notes version seen on this device. */
  notesSeen: string | null;
  /** The downloaded update seen in the panel. */
  updateSeen: string | null;
  /** When this session first saw sync failing; cleared by a successful sync. */
  errorSince: number | null;

  openPanel: (tab?: NotificationTab) => void;
  /** Closes the panel; the due tasks and updates it showed count as read from now on. */
  closePanel: () => void;
  setTab: (tab: NotificationTab) => void;
  loadDue: () => Promise<void>;
  loadVersion: () => Promise<void>;
  setProfile: (status: AccountStatus | null) => void;
  /** Follows the sync state to tell how long it has been failing. */
  noteSync: () => void;
  markAllRead: () => void;
  /** Answered (joined or declined): it never counts as new again, should it come back the same. */
  markInvitationRead: (invitation: Invitation) => void;
  /** Opens a due task on its board (switching boards when needed) in the task panel. */
  openDueTask: (task: DueTask) => Promise<void>;
}

/** "YYYY-MM-DD" of a local day. */
export function localDay(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${String(d.getFullYear()).padStart(4, '0')}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
const dayAfter = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1);

export const profileKey = (status: AccountStatus | null): string | null =>
  !status ? null : status.profile === 'account' && status.user ? `account:${status.user.id}` : 'local';

/** Read marks are kept for what is listed now first; old ones are dropped past this many. */
const KEEP_READ = 300;
const keep = (now: string[], before: string[]) => [...new Set([...now, ...before])].slice(0, KEEP_READ);

/** Everything `buildFeed` needs, from the stores as they are now. */
function feedInputNow(n: NotificationsState, now = Date.now()): FeedInput {
  const account = useAccount.getState();
  const updater = useUpdater.getState();
  return {
    profile: n.profile,
    read: n.read,
    invitations: useProjects.getState().invitations,
    due: n.due,
    notes: RELEASE_NOTES,
    version: n.version,
    notesSeen: n.notesSeen,
    update: updater.phase === 'ready' || updater.phase === 'installing' ? updater.info : null,
    updateSeen: n.updateSeen,
    sync: syncProblem(account.status?.signedIn ?? false, account.sync, n.errorSince, now),
  };
}

/** Resolves once the board has loaded (true) or failed / taken too long (false). */
function boardReady(timeoutMs = 15_000): Promise<boolean> {
  const status = useBoard.getState().status;
  if (status === 'ready') return Promise.resolve(true);
  return new Promise((resolve) => {
    const done = (ok: boolean) => {
      off();
      clearTimeout(timer);
      resolve(ok);
    };
    const off = useBoard.subscribe((s) => (s.status === 'ready' ? done(true) : s.status === 'error' ? done(false) : undefined));
    const timer = setTimeout(() => done(false), timeoutMs);
  });
}

let dueRequest = 0;

export const useNotifications = create<NotificationsState>((set, get) => {
  const setRead = (read: ProfileRead) => {
    set({ read });
    const { profile } = get();
    if (profile) saveProfileRead(profile, read);
  };
  const markNotesSeen = () => {
    const { version, notesSeen } = get();
    if (!version || (notesSeen && compareVersions(notesSeen, version) >= 0)) return;
    saveAppMark('notesSeen', version);
    set({ notesSeen: version });
  };
  const markUpdateSeen = (update: FeedInput['update']) => {
    if (!update || get().updateSeen === update.version) return;
    saveAppMark('updateSeen', update.version);
    set({ updateSeen: update.version });
  };
  const markDueRead = () => {
    const { read, due } = get();
    const now = due.map(dueKey);
    if (now.every((k) => read.due.includes(k))) return;
    setRead({ ...read, due: keep(now, read.due) });
  };

  return {
    open: false,
    tab: 'all',
    viewed: [],
    due: [],
    dueStatus: 'idle',
    dueError: null,
    version: null,
    profile: null,
    read: EMPTY_READ,
    notesSeen: loadAppMark('notesSeen'),
    updateSeen: loadAppMark('updateSeen'),
    errorSince: null,

    openPanel: (tab = 'all') => {
      set({ open: true, tab, viewed: [tab] });
      void get().loadDue();
    },

    closePanel: () => {
      const { open, viewed } = get();
      if (!open) return;
      const saw = (t: NotificationTab) => viewed.includes(t) || viewed.includes('all');
      if (saw('due')) markDueRead();
      if (saw('updates')) {
        markNotesSeen();
        markUpdateSeen(feedInputNow(get()).update);
      }
      set({ open: false, viewed: [] });
    },

    setTab: (tab) => set((s) => ({ tab, viewed: s.viewed.includes(tab) ? s.viewed : [...s.viewed, tab] })),

    loadDue: async () => {
      const req = ++dueRequest;
      const today = new Date();
      if (get().dueStatus !== 'ready') set({ dueStatus: 'loading', dueError: null });
      try {
        const due = await api.notificationsDue(localDay(today), localDay(dayAfter(today)));
        if (req === dueRequest) set({ due, dueStatus: 'ready', dueError: null });
      } catch (e) {
        // Keep what was listed; say so only when there is nothing to show.
        if (req === dueRequest && get().dueStatus !== 'ready') set({ dueStatus: 'error', dueError: errorMessage(e) });
      }
    },

    loadVersion: async () => {
      try {
        const { version } = await api.appInfo();
        // A fresh install starts with its own release notes read: they are news to someone updating, not installing.
        if (!get().notesSeen) {
          saveAppMark('notesSeen', version);
          set({ notesSeen: version });
        }
        set({ version });
      } catch {
        // Without a version every bundled note is listed, none as new.
      }
    },

    setProfile: (status) => {
      const profile = profileKey(status);
      if (profile === get().profile) return;
      set({ profile, read: profile ? loadProfileRead(profile) : EMPTY_READ });
    },

    noteSync: () => {
      const { sync } = useAccount.getState();
      const since = get().errorSince;
      if (!sync || sync.state === 'idle' || sync.state === 'disabled') {
        if (since !== null) set({ errorSince: null });
      } else if (sync.state === 'error' && since === null) {
        set({ errorSince: Date.now() });
      } else if (since !== null && sync.lastSyncAt !== null && sync.lastSyncAt >= since) {
        set({ errorSince: null });
      }
    },

    markAllRead: () => {
      const input = feedInputNow(get());
      const { read } = get();
      setRead({
        invitations: keep(input.invitations.map(invitationKey), read.invitations),
        due: keep(input.due.map(dueKey), read.due),
        sync: input.sync?.key ?? read.sync,
      });
      markNotesSeen();
      markUpdateSeen(input.update);
    },

    markInvitationRead: (invitation) => {
      const { read } = get();
      const key = invitationKey(invitation);
      if (!read.invitations.includes(key)) setRead({ ...read, invitations: keep([key], read.invitations) });
    },

    openDueTask: async (task) => {
      get().closePanel();
      const projects = useProjects.getState();
      if (currentProject(projects)?.id !== task.projectId && !(await projects.switchTo(task.projectId))) return;
      useApp.getState().setView({ kind: 'module', id: 'board' });
      if (!(await boardReady())) {
        toast({ title: S.notifications.openTaskFailed, description: useBoard.getState().error ?? undefined, variant: 'error' });
        return;
      }
      useBoard.getState().select(task.id);
    },
  };
});

/** What the bell lists and counts now. `now` moves the "failing for 30 minutes" check along. */
export function useNotificationFeed(now: number): Feed {
  const profile = useNotifications((s) => s.profile);
  const read = useNotifications((s) => s.read);
  const due = useNotifications((s) => s.due);
  const version = useNotifications((s) => s.version);
  const notesSeen = useNotifications((s) => s.notesSeen);
  const updateSeen = useNotifications((s) => s.updateSeen);
  const errorSince = useNotifications((s) => s.errorSince);
  const invitations = useProjects((s) => s.invitations);
  const phase = useUpdater((s) => s.phase);
  const info = useUpdater((s) => s.info);
  const signedIn = useAccount((s) => s.status?.signedIn ?? false);
  const sync = useAccount((s) => s.sync);
  const update = phase === 'ready' || phase === 'installing' ? info : null;
  const problem = useMemo(() => syncProblem(signedIn, sync, errorSince, now), [signedIn, sync, errorSince, now]);
  return useMemo(
    () => buildFeed({ profile, read, invitations, due, notes: RELEASE_NOTES, version, notesSeen, update, updateSeen, sync: problem }),
    [profile, read, invitations, due, version, notesSeen, update, updateSeen, problem],
  );
}

/** The feed, re-read every minute (the bell and its panel). */
export function useNotificationFeedNow(): { feed: Feed; now: number } {
  const now = useNow(60_000);
  return { feed: useNotificationFeed(now), now };
}

/** Invitations toasted together when they arrive this close to each other. */
const INVITATION_BATCH_MS = 800;
const DUE_DEBOUNCE_MS = 400;

/**
 * Keeps the bell current; App calls it once and runs the returned cleanup on unmount. Due tasks are read again when the
 * board changes here, another board becomes current, the window comes back into focus and at midnight
 * (`workdesk://data-changed` calls `loadDue` from App). New invitations get a toast, never on the first load.
 */
export function startNotifications(): () => void {
  const st = useNotifications.getState;
  void st().loadVersion();
  st().setProfile(useAccount.getState().status);
  st().noteSync();
  void st().loadDue();

  const offAccount = useAccount.subscribe((s, prev) => {
    if (s.status !== prev.status) st().setProfile(s.status);
    if (s.sync !== prev.sync) st().noteSync();
  });

  let dueTimer: ReturnType<typeof setTimeout> | undefined;
  const dueSoon = () => {
    clearTimeout(dueTimer);
    dueTimer = setTimeout(() => void st().loadDue(), DUE_DEBOUNCE_MS);
  };
  // Edits here (a due date, a move to a done column) change what is due; data-changed only covers other writers.
  const offBoard = useBoard.subscribe((s, prev) => {
    if (s.tasks !== prev.tasks || s.columns !== prev.columns) dueSoon();
  });

  // Invitation keys already known; null until the first list arrived (that one is not news).
  let known: Set<string> | null = null;
  let fresh: Invitation[] = [];
  let batchTimer: ReturnType<typeof setTimeout> | undefined;
  const announce = () => {
    const { open, read } = st();
    const unread = fresh.filter((i) => !read.invitations.includes(invitationKey(i)));
    fresh = [];
    if (open || unread.length === 0) return;
    const one = unread.length === 1 ? unread[0] : null;
    toast({
      title: one ? S.projects.invitedYou(one.invitedByName || one.invitedByEmail, one.projectName) : S.notifications.newInvitations(unread.length),
      action: { label: S.notifications.view, onClick: () => st().openPanel('invitations') },
    });
  };
  const seed = (invitations: Invitation[]) => (known = new Set(invitations.map(invitationKey)));
  if (useProjects.getState().status === 'ready') seed(useProjects.getState().invitations);
  const offProjects = useProjects.subscribe((s, prev) => {
    if (s.projects !== prev.projects) dueSoon();
    if (s.status !== 'ready') {
      // A profile switch starts over: its first list is not news either.
      known = null;
      fresh = [];
      return;
    }
    if (known === null) {
      seed(s.invitations);
      return;
    }
    if (s.invitations === prev.invitations) return;
    const added = s.invitations.filter((i) => !known!.has(invitationKey(i)));
    s.invitations.forEach((i) => known!.add(invitationKey(i)));
    if (added.length === 0) return;
    fresh.push(...added);
    clearTimeout(batchTimer);
    batchTimer = setTimeout(announce, INVITATION_BATCH_MS);
  });

  const onFocus = () => void st().loadDue();
  window.addEventListener('focus', onFocus);

  // At midnight tomorrow becomes today: read the due tasks again.
  let midnight: ReturnType<typeof setTimeout> | undefined;
  const scheduleMidnight = () => {
    const now = new Date();
    midnight = setTimeout(
      () => {
        void st().loadDue();
        scheduleMidnight();
      },
      dayAfter(now).getTime() - now.getTime() + 1000,
    );
  };
  scheduleMidnight();

  return () => {
    offAccount();
    offBoard();
    offProjects();
    window.removeEventListener('focus', onFocus);
    clearTimeout(dueTimer);
    clearTimeout(batchTimer);
    clearTimeout(midnight);
  };
}

/** The app switched database: the panel closes, due tasks are read again (read marks follow the account status). */
export function notificationsForProfile() {
  const st = useNotifications.getState;
  dueRequest++;
  useNotifications.setState({ open: false, viewed: [], due: [], dueStatus: 'idle', dueError: null });
  void st().loadDue();
}
