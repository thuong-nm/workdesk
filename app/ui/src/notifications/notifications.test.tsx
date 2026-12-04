import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { DueTask, GeneralNotification, Invitation, SyncStatus } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const mocks = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { useNotifications } = await import('./store');
const { buildFeed, syncProblem, SYNC_FAILING_MS } = await import('./feed');
const { EMPTY_READ } = await import('./readState');
const { useAccount } = await import('@/stores/account');
const { useApp } = await import('@/stores/app');
const { useProjects } = await import('@/stores/projects');
const { useUpdater } = await import('@/stores/updater');
const { useToasts } = await import('@/stores/toasts');
const { useBoard } = await import('@/modules/board/store');
const { useTrash } = await import('@/trash/store');
const { App } = await import('@/App');

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useNotifications.setState({ ...useNotifications.getInitialState(), notesSeen: null, updateSeen: null }, true);
  useAccount.setState(useAccount.getInitialState(), true);
  useApp.setState(useApp.getInitialState(), true);
  useProjects.setState(useProjects.getInitialState(), true);
  useUpdater.setState(useUpdater.getInitialState(), true);
  useBoard.setState(useBoard.getInitialState(), true);
  useTrash.getState().reset();
  useToasts.setState({ toasts: [] });
});

const due = (over: Partial<DueTask>): DueTask => ({
  id: 'k1',
  title: 'Sửa lỗi tiếng Việt',
  dueDate: '2026-12-03',
  startDate: null,
  when: 'today',
  columnId: 'c1',
  columnName: 'Pending',
  columnColor: 'pencil',
  projectId: 'w-me',
  projectName: 'Personal',
  personal: true,
  role: 'owner',
  ...over,
});
const second: Invitation = { ...fx.invitation, projectId: 'w-q2', projectName: 'Ra mắt sản phẩm', invitedByName: 'Nguyễn Văn An', invitedAt: Date.now() - 60_000 };

/** Signed in to the account; its boards are listed and the personal one is current. */
function signedIn() {
  mockApi.accountStatus.mockResolvedValue(fx.signedIn);
  mockApi.syncStatus.mockResolvedValue(fx.syncIdle());
  mockApi.projectsList.mockResolvedValue(fx.accountBoards());
}

async function renderApp() {
  render(<App />);
  await screen.findByText('Sửa lỗi tiếng Việt');
  await waitFor(() => expect(useNotifications.getState().profile).not.toBeNull());
  await waitFor(() => expect(useProjects.getState().status).toBe('ready'));
}

const bell = () => within(screen.getByRole('navigation', { name: 'Modules' })).getByRole('button', { name: /^Notifications/ });
const panel = () => screen.getByRole('dialog', { name: 'Notifications' });
const tab = (name: RegExp) => within(panel()).getByRole('tab', { name });
const toastTitles = () => useToasts.getState().toasts.map((t) => t.title);

async function openBell() {
  fireEvent.click(bell());
  return screen.findByRole('dialog', { name: 'Notifications' });
}

describe('bell', () => {
  it('counts what is new, capped at 9+, and lists it by kind with counts', async () => {
    signedIn();
    mockApi.notificationsDue.mockResolvedValue(Array.from({ length: 12 }, (_, i) => due({ id: `d${i}`, title: `Task ${i}` })));
    await renderApp();
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications, 12 new'));
    expect(within(bell()).getByText('9+')).toBeInTheDocument();

    await openBell();
    expect(mockApi.notificationsDue).toHaveBeenCalledWith(expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/), expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/));
    expect(tab(/^All/)).toHaveAttribute('aria-selected', 'true');
    expect(tab(/^All/)).toHaveTextContent('All12');
    expect(tab(/^Due/)).toHaveAccessibleName('Due, 12, 12 new');
    expect(tab(/^Invitations/)).toHaveAccessibleName('Invitations, 0');

    fireEvent.click(tab(/^Invitations/));
    expect(tab(/^Invitations/)).toHaveAttribute('aria-selected', 'true');
    expect(within(panel()).getByText('No invitations.')).toBeInTheDocument();
    fireEvent.click(tab(/^Updates/));
    expect(within(panel()).getByText('Workdesk 0.1.0')).toBeInTheDocument();
  });

  it('"Mark all as read" clears the badge on this device, and is off when nothing is new', async () => {
    signedIn();
    mockApi.notificationsDue.mockResolvedValue([due({})]);
    mockApi.projectsInvitations.mockResolvedValue([fx.invitation]);
    await renderApp();
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications, 2 new'));

    await openBell();
    // Opening the Invitations tab alone does not read them.
    fireEvent.click(tab(/^Invitations/));
    fireEvent.click(within(panel()).getByRole('button', { name: 'Mark all as read' }));
    expect(bell()).toHaveAccessibleName('Notifications');
    expect(within(panel()).getByRole('button', { name: 'Mark all as read' })).toBeDisabled();
    // Still listed, no longer new.
    expect(within(panel()).getByText('Phạm Thu Hà invited you to “Kế hoạch Q1”')).toBeInTheDocument();
    expect(within(panel()).queryByText('New')).toBeNull();
    expect(JSON.parse(localStorage.getItem('workdesk.notifications.read.account:u1')!)).toMatchObject({
      invitations: [`w-q1|${fx.invitation.invitedAt}`],
      due: ['k1|2026-12-03'],
    });
  });

  it('closing the panel reads the due tasks it showed, not the invitations', async () => {
    signedIn();
    mockApi.notificationsDue.mockResolvedValue([due({})]);
    mockApi.projectsInvitations.mockResolvedValue([fx.invitation]);
    await renderApp();
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications, 2 new'));
    await openBell();
    fireEvent.keyDown(panel(), { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Notifications' })).toBeNull());
    expect(bell()).toHaveAccessibleName('Notifications, 1 new');
    expect(bell()).toHaveFocus();
  });
});

describe('due', () => {
  it('groups Overdue / Today / Tomorrow and opens a task on its own board', async () => {
    signedIn();
    mockApi.notificationsDue.mockResolvedValue([
      due({ id: 'k2', title: 'Viết tài liệu', when: 'overdue', dueDate: '2026-11-30' }),
      due({ id: 'k3', title: 'Kéo thả thẻ', projectId: 'w-web', projectName: 'Website relaunch', personal: false, columnName: 'Inprocess', columnColor: 'blue' }),
      due({ id: 'k1', when: 'upcoming', dueDate: '2026-12-04' }),
    ]);
    await renderApp();
    await openBell();
    fireEvent.click(tab(/^Due/));
    const headings = within(panel()).getAllByRole('heading', { level: 3 }).map((h) => h.textContent);
    expect(headings).toEqual(['Overdue', 'Today', 'Tomorrow']);
    const row = within(panel()).getByRole('button', { name: /Kéo thả thẻ/ });
    expect(row).toHaveTextContent('Website relaunch');
    expect(row).toHaveTextContent('Inprocess');
    // The personal board is not named.
    expect(within(panel()).getByRole('button', { name: /Viết tài liệu/ })).not.toHaveTextContent('Personal');

    fireEvent.click(row);
    await waitFor(() => expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-web'));
    const details = await screen.findByRole('complementary', { name: 'Task details' });
    expect(within(details).getByDisplayValue('Kéo thả thẻ')).toBeInTheDocument();
    expect(useBoard.getState().selectedId).toBe('k3');
    expect(screen.queryByRole('dialog', { name: 'Notifications' })).toBeNull();
  });

  it('reads again when the data changes', async () => {
    signedIn();
    await renderApp();
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));
    const calls = mockApi.notificationsDue.mock.calls.length;
    mockApi.notificationsDue.mockResolvedValue([due({})]);
    act(() => mocks.dataChangedHandler!());
    await waitFor(() => expect(mockApi.notificationsDue.mock.calls.length).toBeGreaterThan(calls));
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications, 1 new'));
  });
});

describe('invitations', () => {
  it('a toast for new ones (batched, never for the first list), whose View opens the tab', async () => {
    signedIn();
    mockApi.projectsInvitations.mockResolvedValue([fx.invitation]);
    await renderApp();
    await waitFor(() => expect(mocks.projectsChangedHandler).toBeTypeOf('function'));
    await new Promise((r) => setTimeout(r, 900));
    expect(toastTitles()).toEqual([]);

    act(() => mocks.projectsChangedHandler!({ projects: fx.accountBoards(), invitations: [fx.invitation, second] }));
    act(() => mocks.projectsChangedHandler!({ projects: fx.accountBoards(), invitations: [fx.invitation, second, { ...second, projectId: 'w-q3' }] }));
    await waitFor(() => expect(toastTitles()).toEqual(['2 new invitations']));
    const t = useToasts.getState().toasts[0];
    act(() => t.action!.onClick());
    expect(tab(/^Invitations/)).toHaveAttribute('aria-selected', 'true');
    expect(within(panel()).getAllByText(/invited you to/)).toHaveLength(3);
  });

  it('no toast while the panel is open', async () => {
    signedIn();
    await renderApp();
    await waitFor(() => expect(mocks.projectsChangedHandler).toBeTypeOf('function'));
    await openBell();
    act(() => mocks.projectsChangedHandler!({ projects: fx.accountBoards(), invitations: [second] }));
    await new Promise((r) => setTimeout(r, 900));
    expect(toastTitles()).toEqual([]);
    expect(within(panel()).getByText('Nguyễn Văn An invited you to “Ra mắt sản phẩm”')).toBeInTheDocument();
  });

  it('Join says the project comes with the next sync; Decline asks first', async () => {
    signedIn();
    mockApi.projectsInvitations.mockResolvedValue([fx.invitation, second]);
    await renderApp();
    await openBell();
    fireEvent.click(tab(/^Invitations/));
    const first = within(panel()).getByText('Phạm Thu Hà invited you to “Kế hoạch Q1”').closest('li')!;
    expect(first).toHaveTextContent('1 hour ago');

    fireEvent.click(within(first).getByRole('button', { name: 'Join' }));
    await waitFor(() => expect(mockApi.projectsJoin).toHaveBeenCalledWith('w-q1'));
    expect(await within(panel()).findByText('Joining “Kế hoạch Q1”…')).toBeInTheDocument();
    expect(toastTitles()).toContain('You joined “Kế hoạch Q1”');

    const other = within(panel()).getByText('Nguyễn Văn An invited you to “Ra mắt sản phẩm”').closest('li')!;
    fireEvent.click(within(other).getByRole('button', { name: 'Decline' }));
    let dialog = await screen.findByRole('dialog', { name: 'Decline the invitation to “Ra mắt sản phẩm”?' });
    expect(dialog).toHaveTextContent('To join later, Nguyễn Văn An has to invite you again.');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(mockApi.projectsDecline).not.toHaveBeenCalled();
    // The question closing does not close the panel.
    expect(panel()).toBeInTheDocument();

    fireEvent.click(within(other).getByRole('button', { name: 'Decline' }));
    dialog = await screen.findByRole('dialog', { name: 'Decline the invitation to “Ra mắt sản phẩm”?' });
    fireEvent.mouseDown(within(dialog).getByRole('button', { name: 'Decline' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Decline' }));
    await waitFor(() => expect(mockApi.projectsDecline).toHaveBeenCalledWith('w-q2'));
    await waitFor(() => expect(within(panel()).queryByText(/Ra mắt sản phẩm/)).toBeNull());

    // The project arrives: projects-changed brings it, and its own toast offers to open it.
    const q1 = { ...fx.sharedProject, id: 'w-q1', name: 'Kế hoạch Q1' };
    act(() => mocks.projectsChangedHandler!({ projects: [...fx.accountBoards(), q1], invitations: [] }));
    expect(toastTitles()).toContain('“Kế hoạch Q1” is ready');
    expect(within(panel()).queryByText('Joining “Kế hoạch Q1”…')).toBeNull();
  });
});

describe('updates', () => {
  it('lists the release notes newest first, unread ones open, and offers a ready update', async () => {
    mockApi.appInfo.mockResolvedValue({ ...fx.appInfo, version: '0.1.1' });
    localStorage.setItem('workdesk.notifications.notesSeen', '0.1.0');
    useNotifications.setState({ notesSeen: '0.1.0' });
    act(() => useUpdater.setState({ phase: 'ready', info: { version: '0.2.0', currentVersion: '0.1.1', date: null, notes: null } }));
    await renderApp();
    await waitFor(() => expect(useNotifications.getState().version).toBe('0.1.1'));
    expect(bell()).toHaveAccessibleName('Notifications, 2 new');

    await openBell();
    fireEvent.click(tab(/^Updates/));
    const versions = within(panel()).getAllByRole('heading', { level: 4 }).map((h) => h.textContent);
    expect(versions).toEqual(['NewWorkdesk 0.1.1', 'Workdesk 0.1.0']);
    const toggles = within(panel()).getAllByRole('button', { name: /^Show (more|less)$/ });
    expect(toggles.map((b) => [b.textContent, b.getAttribute('aria-expanded')])).toEqual([
      ['Show less', 'true'],
      ['Show more', 'false'],
    ]);
    fireEvent.click(toggles[1]);
    expect(toggles[1]).toHaveAttribute('aria-expanded', 'true');

    expect(within(panel()).getByText('Update ready — Workdesk 0.2.0')).toBeInTheDocument();
    fireEvent.click(within(panel()).getByRole('button', { name: 'Restart now' }));
    await waitFor(() => expect(mockApi.updateInstall).toHaveBeenCalled());

    fireEvent.keyDown(panel(), { key: 'Escape' });
    expect(localStorage.getItem('workdesk.notifications.notesSeen')).toBe('0.1.1');
    expect(localStorage.getItem('workdesk.notifications.updateSeen')).toBe('0.2.0');
    expect(bell()).toHaveAccessibleName('Notifications');
  });

  it('a fresh install starts with its own notes read', async () => {
    await renderApp();
    await waitFor(() => expect(useNotifications.getState().version).toBe('0.1.0'));
    expect(localStorage.getItem('workdesk.notifications.notesSeen')).toBe('0.1.0');
    expect(bell()).toHaveAccessibleName('Notifications');
    await openBell();
    expect(within(panel()).getByText('All caught up.')).toBeInTheDocument();
  });
});

describe('sync problems', () => {
  const status = (patch: Partial<SyncStatus>): SyncStatus => ({ ...fx.syncIdle(), ...patch });

  it('an ended sign-in is listed while it lasts and opens Settings → Account', async () => {
    signedIn();
    await renderApp();
    await waitFor(() => expect(mocks.syncStatusHandler).toBeTypeOf('function'));
    act(() => mocks.syncStatusHandler!(status({ state: 'signedOut', lastErrorCode: 'signed_out', lastError: 'Your sign-in has ended.' })));
    expect(bell()).toHaveAccessibleName('Notifications, 1 new');

    await openBell();
    fireEvent.click(within(panel()).getByRole('button', { name: 'Mark all as read' }));
    expect(bell()).toHaveAccessibleName('Notifications');
    const entry = within(panel()).getByRole('button', { name: /Your sign-in has ended/ });
    fireEvent.click(entry);
    expect(screen.getByRole('tab', { name: 'Account' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.queryByRole('dialog', { name: 'Notifications' })).toBeNull();

    // Back to normal: gone from the list.
    act(() => mocks.syncStatusHandler!(status({})));
    await openBell();
    expect(within(panel()).queryByText(/Your sign-in has ended/)).toBeNull();
  });

  it('counts failing sync only after 30 minutes, and outdated apps at once', () => {
    const now = 1_800_000_000_000;
    const failing = status({ state: 'error', lastErrorCode: 'server', lastError: 'Down.' });
    expect(syncProblem(true, failing, now - SYNC_FAILING_MS + 1, now)).toBeNull();
    expect(syncProblem(true, failing, now - SYNC_FAILING_MS, now)).toEqual({ kind: 'failing', key: `failing|${now - SYNC_FAILING_MS}` });
    expect(syncProblem(true, status({ state: 'error', lastErrorCode: 'unsupported_protocol' }), null, now)?.kind).toBe('outdated');
    expect(syncProblem(true, status({ state: 'offline', lastErrorCode: 'offline' }), now - 2 * SYNC_FAILING_MS, now)).toBeNull();
    expect(syncProblem(false, status({ state: 'signedOut' }), null, now)).toBeNull();
  });
});

describe('feed', () => {
  const input = {
    profile: null,
    read: EMPTY_READ,
    general: [] as GeneralNotification[],
    invitations: [fx.invitation],
    due: [due({})],
    notes: [],
    version: '0.1.0',
    notesSeen: '0.1.0',
    update: null,
    updateSeen: null,
    sync: null,
  };

  it('counts nothing as new until it knows whose read marks apply', () => {
    expect(buildFeed(input).unread.all).toBe(0);
    expect(buildFeed({ ...input, profile: 'local' }).unread).toEqual({ all: 2, general: 0, invitations: 1, updates: 0, due: 1 });
    // A due date that moved notifies again.
    const read = { ...EMPTY_READ, due: ['k1|2026-12-01'] };
    expect(buildFeed({ ...input, profile: 'local', read }).unread.due).toBe(1);
  });

  it('counts the unread general notifications (read in the database, so whatever the profile); read ones stay listed', () => {
    const feed = buildFeed({ ...input, invitations: [], due: [], general: [fx.assigned, { ...fx.roleChanged, read: true }] });
    expect(feed.unread).toEqual({ all: 1, general: 1, invitations: 0, updates: 0, due: 0 });
    expect(feed.counts).toEqual({ all: 1, general: 1, invitations: 0, updates: 0, due: 0 });
    expect(feed.general.map((n) => n.id)).toEqual(['41', '40']);
    expect(feed.newGeneral.map((n) => n.id)).toEqual(['41']);
    expect(feed.isNewGeneral(fx.assigned)).toBe(true);
  });
});

describe('general', () => {
  /** Read, three days old, from a project this account is no longer in. */
  const removed: GeneralNotification = {
    ...fx.roleChanged,
    id: '39',
    kind: 'removedFromProject',
    projectId: 'w-old',
    projectName: 'Dự án cũ',
    role: '',
    createdAt: Date.now() - 3 * 86_400_000,
    read: true,
  };
  /** Read, and the task is no longer on a board here. */
  const gone: GeneralNotification = { ...fx.assigned, id: '38', taskTitle: 'Việc đã xoá', taskAvailable: false, createdAt: Date.now() - 4 * 86_400_000, read: true };
  const readAll = (list: GeneralNotification[]) => list.map((n) => ({ ...n, read: true }));

  it('lists what others did; the unread ones count in the tab and the badge, and All lists only those', async () => {
    signedIn();
    mockApi.notificationsGeneral.mockResolvedValue([fx.assigned, fx.roleChanged, removed, gone]);
    await renderApp();
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications, 2 new'));

    await openBell();
    expect(within(panel()).getAllByRole('tab').map((t) => t.getAttribute('aria-label')!.split(',')[0])).toEqual([
      'All',
      'General',
      'Invitations',
      'Updates',
      'Due',
    ]);
    expect(tab(/^General/)).toHaveAccessibleName('General, 2, 2 new');
    const section = within(panel()).getByRole('heading', { level: 3, name: 'General' }).closest('section')!;
    expect(within(section).getAllByRole('listitem')).toHaveLength(2);
    expect(within(panel()).queryByText(/removed you from/)).toBeNull();

    fireEvent.click(tab(/^General/));
    const items = within(panel()).getAllByRole('listitem');
    expect(items.map((li) => li.textContent)).toEqual([
      'NewNguyễn Văn An assigned you “Kéo thả thẻ”Website relaunch · 5 minutes ago',
      'NewPhạm Thu Hà made you Manager in “Nhóm thiết kế”2 hours ago',
      'Phạm Thu Hà removed you from “Dự án cũ”3 days ago',
      'Nguyễn Văn An assigned you “Việc đã xoá”Website relaunch · 4 days ago',
    ]);
    // A task on a board here and a project still here open; the rest has nothing to open.
    expect(within(items[0]).getByRole('button')).toBeInTheDocument();
    expect(within(items[1]).getByRole('button')).toBeInTheDocument();
    expect(within(items[2]).queryByRole('button')).toBeNull();
    expect(within(items[3]).queryByRole('button')).toBeNull();
  });

  it('closing the panel after General (or All) was shown marks what it listed read, in the database', async () => {
    signedIn();
    const list = [fx.assigned, fx.roleChanged, removed];
    mockApi.notificationsGeneral.mockResolvedValue(list);
    await renderApp();
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications, 2 new'));
    // Another tab alone does not read them.
    act(() => useNotifications.getState().openPanel('invitations'));
    act(() => useNotifications.getState().closePanel());
    expect(mockApi.notificationsMarkRead).not.toHaveBeenCalled();

    await openBell();
    fireEvent.click(tab(/^General/));
    mockApi.notificationsGeneral.mockResolvedValue(readAll(list));
    const calls = mockApi.notificationsGeneral.mock.calls.length;
    fireEvent.keyDown(panel(), { key: 'Escape' });
    // At once, then read again from the database.
    expect(bell()).toHaveAccessibleName('Notifications');
    expect(mockApi.notificationsMarkRead).toHaveBeenCalledWith(['41', '40']);
    await waitFor(() => expect(mockApi.notificationsGeneral.mock.calls.length).toBeGreaterThan(calls));
    expect(bell()).toHaveAccessibleName('Notifications');
  });

  it('"Mark all as read" marks every one read, and they stay listed', async () => {
    signedIn();
    mockApi.notificationsGeneral.mockResolvedValue([fx.assigned, fx.roleChanged]);
    await renderApp();
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications, 2 new'));
    await openBell();
    mockApi.notificationsGeneral.mockResolvedValue(readAll([fx.assigned, fx.roleChanged]));
    fireEvent.click(within(panel()).getByRole('button', { name: 'Mark all as read' }));
    expect(mockApi.notificationsMarkRead).toHaveBeenCalledWith(null);
    expect(bell()).toHaveAccessibleName('Notifications');
    fireEvent.click(tab(/^General/));
    expect(within(panel()).getAllByRole('listitem')).toHaveLength(2);
    expect(within(panel()).queryByText('New')).toBeNull();
  });

  it('a toast for new unread ones (batched, never for the first list), whose View opens the tab', async () => {
    signedIn();
    // Unread, but already there at start: not news (it would have joined the toast below).
    mockApi.notificationsGeneral.mockResolvedValue([fx.roleChanged]);
    await renderApp();
    await waitFor(() => expect(useNotifications.getState().generalStatus).toBe('ready'));
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));

    const assigned = { ...fx.assigned, createdAt: Date.now() };
    mockApi.notificationsGeneral.mockResolvedValue([assigned, fx.roleChanged]);
    act(() => mocks.dataChangedHandler!());
    await waitFor(() => expect(toastTitles()).toEqual(['Nguyễn Văn An assigned you “Kéo thả thẻ”']));

    const more = [
      { ...assigned, id: '43' },
      { ...assigned, id: '42' },
    ];
    mockApi.notificationsGeneral.mockResolvedValue([...more, assigned, fx.roleChanged]);
    act(() => mocks.dataChangedHandler!());
    await waitFor(() => expect(toastTitles()).toContain('2 new notifications'));
    const t = useToasts.getState().toasts.at(-1)!;
    act(() => t.action!.onClick());
    expect(tab(/^General/)).toHaveAttribute('aria-selected', 'true');
  });

  it('no toast for what was recorded before the first list (a new device catching up)', async () => {
    signedIn();
    mockApi.notificationsGeneral.mockResolvedValue([]);
    await renderApp();
    await waitFor(() => expect(useNotifications.getState().generalStatus).toBe('ready'));
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));

    // The first sync brings an event from two hours ago: listed as new, not announced.
    const waiting = { ...fx.assigned, createdAt: Date.now() - 2 * 60 * 60_000 };
    mockApi.notificationsGeneral.mockResolvedValue([waiting]);
    act(() => mocks.dataChangedHandler!());
    await waitFor(() => expect(useNotifications.getState().general).toHaveLength(1));
    await new Promise((resolve) => setTimeout(resolve, 900));
    expect(toastTitles()).toEqual([]);
  });

  it('no toast while the panel is open', async () => {
    signedIn();
    await renderApp();
    await waitFor(() => expect(useNotifications.getState().generalStatus).toBe('ready'));
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));
    await openBell();
    mockApi.notificationsGeneral.mockResolvedValue([fx.assigned]);
    act(() => mocks.dataChangedHandler!());
    expect(await within(panel()).findByText('Nguyễn Văn An assigned you “Kéo thả thẻ”')).toBeInTheDocument();
    await new Promise((r) => setTimeout(r, 900));
    expect(toastTitles()).toEqual([]);
  });

  it('opens the assigned task on its own board, and the board of the project whose role changed', async () => {
    signedIn();
    mockApi.notificationsGeneral.mockResolvedValue([fx.assigned, fx.roleChanged]);
    await renderApp();
    await openBell();
    fireEvent.click(tab(/^General/));
    fireEvent.click(within(panel()).getByRole('button', { name: /assigned you/ }));
    await waitFor(() => expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-web'));
    const details = await screen.findByRole('complementary', { name: 'Task details' });
    expect(within(details).getByDisplayValue('Kéo thả thẻ')).toBeInTheDocument();
    expect(useBoard.getState().selectedId).toBe('k3');
    expect(screen.queryByRole('dialog', { name: 'Notifications' })).toBeNull();
    // The panel showed them: read now.
    expect(mockApi.notificationsMarkRead).toHaveBeenCalledWith(['41', '40']);

    act(() => useApp.getState().setView({ kind: 'trash' }));
    await openBell();
    fireEvent.click(tab(/^General/));
    fireEvent.click(within(panel()).getByRole('button', { name: /made you Manager/ }));
    await waitFor(() => expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-design'));
    expect(useApp.getState().view).toEqual({ kind: 'module', id: 'board' });
  });

  it('a click on a system notification opens its task, or the bell on its tab', async () => {
    signedIn();
    await renderApp();
    await waitFor(() => expect(mocks.notificationOpenHandler).toBeTypeOf('function'));
    act(() => mocks.notificationOpenHandler!({ tab: 'invitations' }));
    expect(tab(/^Invitations/)).toHaveAttribute('aria-selected', 'true');
    // Already open: it switches tabs.
    act(() => mocks.notificationOpenHandler!({ tab: 'due', projectId: null, taskId: null }));
    expect(tab(/^Due/)).toHaveAttribute('aria-selected', 'true');

    act(() => mocks.notificationOpenHandler!({ tab: 'general', projectId: 'w-web', taskId: 'k3' }));
    await waitFor(() => expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-web'));
    expect(await screen.findByRole('complementary', { name: 'Task details' })).toBeInTheDocument();
    expect(useBoard.getState().selectedId).toBe('k3');
    expect(screen.queryByRole('dialog', { name: 'Notifications' })).toBeNull();
  });

  it('reads them again from the other database on a profile switch', async () => {
    signedIn();
    mockApi.notificationsGeneral.mockResolvedValue([fx.assigned]);
    await renderApp();
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications, 1 new'));
    await waitFor(() => expect(mocks.profileChangedHandler).toBeTypeOf('function'));
    mockApi.accountStatus.mockResolvedValue(fx.signedOut);
    mockApi.projectsList.mockResolvedValue([fx.localBoard]);
    mockApi.notificationsGeneral.mockResolvedValue([]);
    const calls = mockApi.notificationsGeneral.mock.calls.length;
    act(() => mocks.profileChangedHandler!());
    await waitFor(() => expect(mockApi.notificationsGeneral.mock.calls.length).toBeGreaterThan(calls));
    await waitFor(() => expect(bell()).toHaveAccessibleName('Notifications'));
    expect(toastTitles()).toEqual([]);
  });
});
