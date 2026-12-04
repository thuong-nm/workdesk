// The notification bell's own state: the panel, the general notifications, the tasks coming due and the read marks.
// The rest of what it lists lives in other stores and is only read here: invitations (stores/projects.ts), the
// downloaded update (stores/updater.ts), the sync state (stores/account.ts). What counts as new is in ./feed.ts.
import { useMemo } from 'react';
import { create } from 'zustand';
import { api, errorMessage, type AccountStatus, type DueTask, type GeneralNotification, type Invitation } from '@/lib/api';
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
  /** What other members did that concerns you (`notifications_general`); read state is in the database. */
  general: GeneralNotification[];
  generalStatus: Status;
  generalError: string | null;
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
  /** Closes the panel; the general notifications, due tasks and updates it showed count as read from now on. */
  closePanel: () => void;
  setTab: (tab: NotificationTab) => void;
  loadGeneral: () => Promise<void>;
  /** In this list at once, then in the database; `null` = all of them. */
  markGeneralRead: (ids: string[] | null) => Promise<void>;
  loadDue: () => Promise<void>;
  loadVersion: () => Promise<void>;
  setProfile: (status: AccountStatus | null) => void;
  /** Follows the sync state to tell how long it has been failing. */
  noteSync: () => void;
  markAllRead: () => void;
  /** Answered (joined or declined): it never counts as new again, should it come back the same. */
  markInvitationRead: (invitation: Invitation) => void;
  /** Closes the panel and shows that project's board (switching boards when needed); false when it can't. */
  openProject: (projectId: string) => Promise<boolean>;
  /** Closes the panel and opens the task on its board (switching boards when needed) in the task panel. */
  openTask: (projectId: string, taskId: string) => Promise<void>;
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
    general: n.general,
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

/** What a general notification says, e.g. "An assigned you “Fix login”" (the panel's row and the toast). */
export function generalText(n: GeneralNotification): string {
  const who = n.actorName || S.notifications.someone;
  if (n.kind === 'taskAssigned') return S.notifications.assignedYou(who, n.taskTitle);
  if (n.kind === 'roleChanged') return S.notifications.madeYou(who, n.role ? S.projects.roles[n.role] : '', n.projectName);
  return S.notifications.removedYou(who, n.projectName);
}

let dueRequest = 0;
let generalRequest = 0;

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
  const markGeneralListedRead = () => {
    const ids = get().general.filter((n) => !n.read).map((n) => n.id);
    if (ids.length > 0) void get().markGeneralRead(ids);
  };

  return {
    open: false,
    tab: 'all',
    viewed: [],
    general: [],
    generalStatus: 'idle',
    generalError: null,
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
      void get().loadGeneral();
      void get().loadDue();
    },

    closePanel: () => {
      const { open, viewed } = get();
      if (!open) return;
      const saw = (t: NotificationTab) => viewed.includes(t) || viewed.includes('all');
      if (saw('general')) markGeneralListedRead();
      if (saw('due')) markDueRead();
      if (saw('updates')) {
        markNotesSeen();
        markUpdateSeen(feedInputNow(get()).update);
      }
      set({ open: false, viewed: [] });
    },

    setTab: (tab) => set((s) => ({ tab, viewed: s.viewed.includes(tab) ? s.viewed : [...s.viewed, tab] })),

    loadGeneral: async () => {
      const req = ++generalRequest;
      if (get().generalStatus !== 'ready') set({ generalStatus: 'loading', generalError: null });
      try {
        const general = await api.notificationsGeneral();
        if (req === generalRequest) set({ general, generalStatus: 'ready', generalError: null });
      } catch (e) {
        // Keep what was listed; say so only when there is nothing to show.
        if (req === generalRequest && get().generalStatus !== 'ready') set({ generalStatus: 'error', generalError: errorMessage(e) });
      }
    },

    markGeneralRead: async (ids) => {
      const marked = ids && new Set(ids);
      // A list read before this would bring them back unread: drop it, and read the list again after.
      generalRequest++;
      set((s) => ({ general: s.general.map((n) => (n.read || (marked && !marked.has(n.id)) ? n : { ...n, read: true })) }));
      try {
        await api.notificationsMarkRead(ids);
      } catch {
        // Not kept: the list read next shows them unread again.
      }
      await get().loadGeneral();
    },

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
      if (input.general.some((n) => !n.read)) void get().markGeneralRead(null);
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

    openProject: async (projectId) => {
      get().closePanel();
      const projects = useProjects.getState();
      if (currentProject(projects)?.id !== projectId && !(await projects.switchTo(projectId))) return false;
      useApp.getState().setView({ kind: 'module', id: 'board' });
      return true;
    },

    openTask: async (projectId, taskId) => {
      if (!(await get().openProject(projectId))) return;
      if (!(await boardReady())) {
        toast({ title: S.notifications.openTaskFailed, description: useBoard.getState().error ?? undefined, variant: 'error' });
        return;
      }
      useBoard.getState().select(taskId);
    },
  };
});

/** What the bell lists and counts now. `now` moves the "failing for 30 minutes" check along. */
export function useNotificationFeed(now: number): Feed {
  const profile = useNotifications((s) => s.profile);
  const read = useNotifications((s) => s.read);
  const general = useNotifications((s) => s.general);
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
    () => buildFeed({ profile, read, general, invitations, due, notes: RELEASE_NOTES, version, notesSeen, update, updateSeen, sync: problem }),
    [profile, read, general, invitations, due, version, notesSeen, update, updateSeen, problem],
  );
}

/** The feed, re-read every minute (the bell and its panel). */
export function useNotificationFeedNow(): { feed: Feed; now: number } {
  const now = useNow(60_000);
  return { feed: useNotificationFeed(now), now };
}

/** Invitations (or general notifications) toasted together when they arrive this close to each other. */
const BATCH_MS = 800;
const DUE_DEBOUNCE_MS = 400;
/** How far the server's clock may be ahead of this one before a new general notification looks old. */
const GENERAL_CLOCK_MARGIN_MS = 5 * 60_000;

/**
 * Keeps the bell current; App calls it once and runs the returned cleanup on unmount. Due tasks are read again when the
 * board changes here, another board becomes current, the window comes back into focus and at midnight
 * (`workdesk://data-changed` calls `loadDue` and `loadGeneral` from App). New invitations and new unread general
 * notifications get a toast, never on the first load.
 */
export function startNotifications(): () => void {
  const st = useNotifications.getState;
  void st().loadVersion();
  st().setProfile(useAccount.getState().status);
  st().noteSync();
  void st().loadGeneral();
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
    batchTimer = setTimeout(announce, BATCH_MS);
  });

  // General notification ids already known; null until the first list arrived (that one is not news). Events recorded
  // before that list (less a margin for the server's clock) are not news either: on a new device the first sync
  // brings them after an empty first list, and the app announces nothing it found waiting (DECISIONS D115).
  let knownGeneral: Set<string> | null = null;
  let generalSince = 0;
  let freshGeneral: GeneralNotification[] = [];
  let generalTimer: ReturnType<typeof setTimeout> | undefined;
  const announceGeneral = () => {
    const { open, general } = st();
    const unread = new Set(general.filter((n) => !n.read).map((n) => n.id));
    const news = freshGeneral.filter((n) => unread.has(n.id));
    freshGeneral = [];
    if (open || news.length === 0) return;
    toast({
      title: news.length === 1 ? generalText(news[0]) : S.notifications.newNotifications(news.length),
      action: { label: S.notifications.view, onClick: () => st().openPanel('general') },
    });
  };
  const seedGeneral = (general: GeneralNotification[]) => {
    knownGeneral = new Set(general.map((n) => n.id));
    generalSince = Date.now() - GENERAL_CLOCK_MARGIN_MS;
  };
  if (st().generalStatus === 'ready') seedGeneral(st().general);
  const offGeneral = useNotifications.subscribe((s, prev) => {
    if (s.generalStatus !== 'ready') {
      // A profile switch starts over: its first list is not news either.
      knownGeneral = null;
      freshGeneral = [];
      return;
    }
    if (knownGeneral === null) {
      seedGeneral(s.general);
      return;
    }
    if (s.general === prev.general) return;
    const added = s.general.filter((n) => !n.read && !knownGeneral!.has(n.id) && n.createdAt >= generalSince);
    s.general.forEach((n) => knownGeneral!.add(n.id));
    if (added.length === 0) return;
    freshGeneral.push(...added);
    clearTimeout(generalTimer);
    generalTimer = setTimeout(announceGeneral, BATCH_MS);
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
    offGeneral();
    window.removeEventListener('focus', onFocus);
    clearTimeout(dueTimer);
    clearTimeout(batchTimer);
    clearTimeout(generalTimer);
    clearTimeout(midnight);
  };
}

/**
 * The app switched database: the panel closes, general notifications and due tasks are read again (read marks follow
 * the account status).
 */
export function notificationsForProfile() {
  const st = useNotifications.getState;
  dueRequest++;
  generalRequest++;
  useNotifications.setState({
    open: false,
    viewed: [],
    general: [],
    generalStatus: 'idle',
    generalError: null,
    due: [],
    dueStatus: 'idle',
    dueError: null,
  });
  void st().loadGeneral();
  void st().loadDue();
}
