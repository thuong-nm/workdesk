import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Project } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const mocks = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { useBoard } = await import('./store');
const { useProjects } = await import('@/stores/projects');
const { useAccount } = await import('@/stores/account');
const { useApp } = await import('@/stores/app');
const { useToasts } = await import('@/stores/toasts');
const { BoardModule } = await import('./BoardModule');
const { Toaster } = await import('@/components/ui/Toaster');
const { App } = await import('@/App');

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useBoard.setState(useBoard.getInitialState(), true);
  useProjects.setState(useProjects.getInitialState(), true);
  useAccount.setState(useAccount.getInitialState(), true);
  useApp.setState(useApp.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

/** Signed in, the account's boards, `current` the shown one. */
function signedIn(current: string = fx.personalBoard.id, boards: Project[] = fx.accountBoards(current)) {
  useAccount.setState({ status: fx.signedIn });
  mockApi.projectsList.mockResolvedValue(boards);
}

async function renderBoard() {
  const utils = render(
    <>
      <BoardModule />
      <Toaster />
    </>,
  );
  await screen.findByText('Sửa lỗi tiếng Việt');
  await waitFor(() => expect(useProjects.getState().status).toBe('ready'));
  return utils;
}

const switcher = () => within(screen.getByRole('heading', { level: 1 })).getByRole('button');
/** Loads of the board shown (My Board also reads each project's columns, naming it). */
const ownColumnLoads = () => mockApi.boardListColumns.mock.calls.filter((c) => c[0] === undefined).length;
const ROCKET = String.fromCodePoint(0x1f680);
const toastTitles = () => useToasts.getState().toasts.map((t) => t.title);

async function openMenu() {
  fireEvent.click(switcher());
  return screen.findByRole('dialog', { name: 'Boards' });
}

async function openShare() {
  fireEvent.click(within(await openMenu()).getByRole('button', { name: 'Settings…' }));
  return screen.findByRole('dialog', { name: /” settings$/ });
}

describe('board switcher', () => {
  it('names the current board and lists your board, then the projects with their member counts', async () => {
    signedIn(fx.personalBoard.id, [...fx.accountBoards(), { ...fx.ownedProject, id: 'w-new', name: 'Draft', registered: false, members: [fx.ownedProject.members[0]] }]);
    await renderBoard();
    expect(switcher()).toHaveTextContent('My board');

    const menu = await openMenu();
    const items = within(within(menu).getByRole('list', { name: 'Boards' })).getAllByRole('button');
    // A project's icon comes first: its emoji, else its code.
    expect(items.map((b) => b.textContent)).toEqual([
      'My board',
      `${ROCKET}Website relaunch22 members`,
      'DSNNhóm thiết kế22 members',
      `${ROCKET}Draftnot synced yet11 member`,
    ]);
    expect(items[0]).toHaveAttribute('aria-current', 'true');
    expect(items[0]).toHaveFocus();
    expect(within(menu).getByRole('button', { name: 'New project…' })).toBeInTheDocument();
    // On your own board there is nothing to share.
    expect(within(menu).queryByRole('button', { name: 'Settings…' })).toBeNull();
    expect(within(menu).queryByText('Shared projects need a Workdesk account.')).toBeNull();
  });

  it('switching makes the project current and reloads the board from scratch', async () => {
    signedIn();
    await renderBoard();
    act(() => useBoard.getState().setFilter({ taskType: 't1' }));
    expect(ownColumnLoads()).toBe(1);

    fireEvent.click(within(await openMenu()).getByRole('button', { name: /^Website relaunch/ }));
    await waitFor(() => expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-web'));
    await waitFor(() => expect(switcher()).toHaveTextContent('Website relaunch'));
    expect(screen.queryByRole('dialog', { name: 'Boards' })).toBeNull();
    await waitFor(() => expect(ownColumnLoads()).toBe(2));
    // The filter named a type of the other board.
    expect(useBoard.getState().filter.taskType).toBe('');

    // Up / Down walk through the menu.
    const menu = await openMenu();
    expect(within(menu).getByRole('button', { name: /^Website relaunch/ })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
    expect(within(menu).getByRole('button', { name: /^Nhóm thiết kế/ })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowUp' });
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowUp' });
    expect(within(menu).getByRole('button', { name: 'My board' })).toHaveFocus();
  });

  it('in the local profile it shows your board and that projects need an account, with a way to sign in', async () => {
    useAccount.setState({ status: fx.signedOut });
    await renderBoard();
    const menu = await openMenu();
    expect(within(menu).getAllByRole('button').map((b) => b.textContent)).toEqual(['My board', 'Sign in…']);
    expect(within(menu).getByText('Shared projects need a Workdesk account.')).toBeInTheDocument();
    expect(within(menu).queryByRole('button', { name: 'New project…' })).toBeNull();

    fireEvent.click(within(menu).getByRole('button', { name: 'Sign in…' }));
    expect(useApp.getState().view).toEqual({ kind: 'settings', section: 'account' });
  });
});

describe('new project', () => {
  it('asks for a name, creates the project and opens it', async () => {
    signedIn();
    await renderBoard();
    fireEvent.click(within(await openMenu()).getByRole('button', { name: 'New project…' }));
    const dialog = await screen.findByRole('dialog', { name: 'New project' });

    fireEvent.click(within(dialog).getByRole('button', { name: 'Create project' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Give the project a name.');
    expect(mockApi.projectsCreate).not.toHaveBeenCalled();
    // A code is required too; it is suggested from the name until edited.
    fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: 'Kế hoạch' } });
    expect(within(dialog).getByLabelText('Code')).toHaveValue('KH');
    fireEvent.change(within(dialog).getByLabelText('Code'), { target: { value: '' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create project' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Give the project a code.');
    expect(mockApi.projectsCreate).not.toHaveBeenCalled();
    fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: '' } });
    fireEvent.change(within(dialog).getByLabelText('Code'), { target: { value: '' } });
    // Typing the code by hand stops the suggestions; it is written upper case.
    await userEvent.type(within(dialog).getByLabelText('Code'), 'web');
    expect(within(dialog).getByLabelText('Code')).toHaveValue('WEB');

    // The command's refusal is shown as it is (D3).
    const taken = 'There is already a board named “Website relaunch”. Pick another name.';
    mockApi.projectsCreate.mockRejectedValueOnce({ code: 'invalid', message: taken });
    await userEvent.type(within(dialog).getByLabelText('Name'), 'Website relaunch');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create project' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(taken);

    mockApi.projectsSetCurrent.mockResolvedValueOnce({ ...fx.ownedProject, id: 'w-new', name: 'Chuyến đi Đà Lạt', registered: false, current: true });
    fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: '  Chuyến đi Đà Lạt ' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create project' }));
    await waitFor(() => expect(mockApi.projectsCreate).toHaveBeenLastCalledWith('Chuyến đi Đà Lạt', 'WEB'));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'New project' })).toBeNull());
    expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-new');
    await waitFor(() => expect(switcher()).toHaveTextContent('Chuyến đi Đà Lạt'));
    // Not synced yet: the menu says so.
    const menu = await openMenu();
    expect(within(menu).getByRole('button', { name: /^Chuyến đi Đà Lạt/ })).toHaveTextContent('not synced yet');
  });
});

describe('share & settings (owner)', () => {
  beforeEach(() => signedIn('w-web'));

  it('lists the members with their roles and the pending invitations; invites by email with a role, emailing a link', async () => {
    await renderBoard();
    const dialog = await openShare();
    expect(within(dialog).getByText('Đặng Thuỳ Trâm (you)')).toBeInTheDocument();
    expect(within(dialog).getByText('an@example.com')).toBeInTheDocument();
    expect(within(dialog).getByText('Owner')).toBeInTheDocument();
    expect(within(dialog).getByLabelText('Role of Nguyễn Văn An')).toHaveValue('manager');
    expect(within(dialog).getByText('lan@example.com')).toBeInTheDocument();
    expect(within(dialog).getByText('invited 2 days ago · Manager')).toBeInTheDocument();
    expect(within(dialog).getByText(/Workdesk emails them a link that opens the project/)).toBeInTheDocument();
    // The owner can't be removed, and has no role to change.
    expect(within(dialog).queryByRole('button', { name: 'Remove Đặng Thuỳ Trâm' })).toBeNull();
    expect(within(dialog).queryByLabelText('Role of Đặng Thuỳ Trâm')).toBeNull();

    const email = within(dialog).getByLabelText('Invite by email');
    await userEvent.type(email, 'binh@example.com');
    const role = within(dialog).getByLabelText('Role');
    expect(role).toHaveValue('manager');
    expect(within(dialog).getByText('Every task and the board itself')).toBeInTheDocument();
    fireEvent.change(role, { target: { value: 'developer' } });
    expect(within(dialog).getByText('Only the tasks assigned to them')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Invite' }));
    await waitFor(() => expect(mockApi.projectsInvite).toHaveBeenCalledWith('w-web', 'binh@example.com', 'developer', 'en'));
    expect(await within(dialog).findByText('binh@example.com')).toBeInTheDocument();
    expect(within(dialog).getByText(/· Developer$/)).toBeInTheDocument();
    expect(within(dialog).getByRole('status')).toHaveTextContent('Invited binh@example.com and emailed them a link to the project.');
    expect(email).toHaveValue('');

    // A server that sent no email: the owner is told to let them know.
    mockApi.projectsInvite.mockResolvedValueOnce({ email: 'chi@example.com', invitedAt: Date.now(), role: 'manager', emailed: false });
    await userEvent.type(email, 'chi@example.com');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Invite' }));
    await waitFor(() =>
      expect(within(dialog).getByRole('status')).toHaveTextContent('Invited chi@example.com. No email went out this time, so tell them it is waiting in Workdesk.'),
    );
  });

  it('changes a member’s role', async () => {
    await renderBoard();
    const dialog = await openShare();
    const role = within(dialog).getByLabelText('Role of Nguyễn Văn An');
    fireEvent.change(role, { target: { value: 'developer' } });
    await waitFor(() => expect(mockApi.projectsSetMemberRole).toHaveBeenCalledWith('w-web', 'u2', 'developer'));
    await waitFor(() => expect(within(dialog).getByLabelText('Role of Nguyễn Văn An')).toHaveValue('developer'));

    mockApi.projectsSetMemberRole.mockRejectedValueOnce({ code: 'offline', message: 'Could not connect.' });
    fireEvent.change(within(dialog).getByLabelText('Role of Nguyễn Văn An'), { target: { value: 'manager' } });
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('This needs a connection to the Workdesk server.');
  });

  it('shows the command’s refusal as it is, and “needs a connection” when offline', async () => {
    await renderBoard();
    const dialog = await openShare();
    const email = within(dialog).getByLabelText('Invite by email');

    const member = 'an@example.com is already a member of “Website relaunch”.';
    mockApi.projectsInvite.mockRejectedValueOnce({ code: 'invalid', message: member });
    fireEvent.change(email, { target: { value: 'an@example.com' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Invite' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(member);

    mockApi.projectsInvite.mockRejectedValueOnce({ code: 'offline', message: 'error sending request for url (https://workdesk.example/v1/projects)' });
    fireEvent.change(email, { target: { value: 'binh@example.com' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Invite' }));
    await waitFor(() =>
      expect(within(dialog).getByRole('alert')).toHaveTextContent('This needs a connection to the Workdesk server. Nothing changed: try again once you are online.'),
    );
  });

  it('cannot invite before the project reached the server', async () => {
    signedIn('w-web', fx.accountBoards('w-web').map((p) => (p.id === 'w-web' ? { ...p, registered: false } : p)));
    await renderBoard();
    const dialog = await openShare();
    expect(within(dialog).getByLabelText('Invite by email')).toBeDisabled();
    expect(within(dialog).getByText(/hasn't reached the server yet/)).toBeInTheDocument();
  });

  it('cancels an invitation, removes a member after asking, renames', async () => {
    await renderBoard();
    let dialog = await openShare();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel the invitation of lan@example.com' }));
    await waitFor(() => expect(mockApi.projectsCancelInvite).toHaveBeenCalledWith('w-web', 'lan@example.com'));
    await waitFor(() => expect(within(dialog).queryByText('lan@example.com')).toBeNull());

    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove Nguyễn Văn An' }));
    const confirm = await screen.findByRole('dialog', { name: 'Remove Nguyễn Văn An?' });
    expect(confirm).toHaveTextContent('They lose “Website relaunch” on their computers at their next sync.');
    fireEvent.click(within(confirm).getByRole('button', { name: 'Remove' }));
    await waitFor(() => expect(mockApi.projectsRemoveMember).toHaveBeenCalledWith('w-web', 'u2'));
    dialog = await screen.findByRole('dialog', { name: '“Website relaunch” settings' });
    expect(within(dialog).queryByText('Nguyễn Văn An')).toBeNull();

    const name = within(dialog).getByLabelText('Project name');
    act(() => name.focus());
    fireEvent.change(name, { target: { value: 'Website 2027' } });
    act(() => name.blur());
    await waitFor(() => expect(mockApi.projectsRename).toHaveBeenCalledWith('w-web', 'Website 2027'));
    expect(await screen.findByRole('dialog', { name: '“Website 2027” settings' })).toBeInTheDocument();
    expect(switcher()).toHaveTextContent('Website 2027');
  });

  it('deletes the project for everyone once its name is typed, then shows your own board', async () => {
    await renderBoard();
    const dialog = await openShare();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete project…' }));
    const confirm = await screen.findByRole('dialog', { name: 'Delete “Website relaunch” for everyone?' });
    expect(confirm).toHaveTextContent('deleted for every member, on every computer');
    const button = within(confirm).getByRole('button', { name: 'Delete project' });
    expect(button).toBeDisabled();
    fireEvent.change(within(confirm).getByLabelText('Type the project name to confirm'), { target: { value: 'Website relaunch' } });
    expect(button).toBeEnabled();

    fireEvent.click(button);
    await waitFor(() => expect(mockApi.projectsDelete).toHaveBeenCalledWith('w-web'));
    await waitFor(() => expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-me'));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(switcher()).toHaveTextContent('My board');
    expect(toastTitles()).toEqual(['“Website relaunch” deleted']);
    expect(useProjects.getState().projects.map((p) => p.id)).toEqual(['w-me', 'w-design']);

    // The sync that follows confirms it: no second toast about the project being gone.
    act(() => useProjects.getState().apply({ projects: [fx.personalBoard, fx.sharedProject], invitations: [] }));
    expect(toastTitles()).toEqual(['“Website relaunch” deleted']);
  });
});

describe('share & settings (editor)', () => {
  it('shows who owns it, no owner tools, and leaving warns that unsynced changes are lost', async () => {
    signedIn('w-design');
    await renderBoard();
    const dialog = await openShare();
    expect(within(dialog).getByText('You can edit everything on this board. Only Phạm Thu Hà can rename it or invite and remove people.')).toBeInTheDocument();
    expect(within(dialog).queryByLabelText('Invite by email')).toBeNull();
    expect(within(dialog).queryByLabelText('Project name')).toBeNull();
    expect(within(dialog).queryByRole('button', { name: /^Remove / })).toBeNull();
    expect(within(dialog).queryByRole('button', { name: 'Delete project…' })).toBeNull();

    fireEvent.click(within(dialog).getByRole('button', { name: 'Leave project…' }));
    const confirm = await screen.findByRole('dialog', { name: 'Leave “Nhóm thiết kế”?' });
    expect(confirm).toHaveTextContent('Changes you made here that have not synced yet are lost.');

    // Offline: nothing changes, and it says why.
    mockApi.projectsLeave.mockRejectedValueOnce({ code: 'offline', message: 'Could not connect.' });
    fireEvent.click(within(confirm).getByRole('button', { name: 'Leave project' }));
    expect(await within(confirm).findByRole('alert')).toHaveTextContent('This needs a connection to the Workdesk server.');
    expect(switcher()).toHaveTextContent('Nhóm thiết kế');

    fireEvent.click(within(confirm).getByRole('button', { name: 'Leave project' }));
    await waitFor(() => expect(mockApi.projectsLeave).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(switcher()).toHaveTextContent('My board'));
    expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-me');
    expect(toastTitles()).toEqual(['You left “Nhóm thiết kế”']);
  });
});

describe('as a developer', () => {
  const asDeveloper = () =>
    fx.accountBoards('w-design').map((p) =>
      p.id === 'w-design' ? { ...p, role: 'developer' as const, members: p.members.map((m) => (m.userId === 'u1' ? { ...m, role: 'developer' as const } : m)) } : p,
    );

  it('says what a developer does, and offers no board changes, deleting or moving tasks', async () => {
    signedIn('w-design', asDeveloper());
    await renderBoard();
    expect(screen.getByText('You see the tasks assigned to you')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Add column/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /^Actions for / })).toBeNull();

    fireEvent.contextMenu(screen.getByText('Sửa lỗi tiếng Việt'));
    const menu = await screen.findByRole('menu');
    expect(within(menu).getByRole('menuitem', { name: 'Open' })).toBeInTheDocument();
    expect(within(menu).queryByRole('menuitem', { name: 'Move to trash' })).toBeNull();
    expect(within(menu).queryByRole('menuitem', { name: /Move to project/ })).toBeNull();
    fireEvent.keyDown(menu, { key: 'Escape' });

    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    expect(within(panel).queryByRole('button', { name: 'Delete' })).toBeNull();
    expect(within(panel).queryByRole('button', { name: 'Move to project…' })).toBeNull();

    const dialog = await openShare();
    expect(within(dialog).getByText(/You're a developer here: you see and work on the tasks assigned to you/)).toBeInTheDocument();
  });
});

describe('a workdesk:// link', () => {
  it('opens a project this account has', async () => {
    signedIn('w-me');
    mockApi.appTakeOpenRequest.mockResolvedValueOnce('w-design');
    render(<App />);
    await waitFor(() => expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-design'));
    await waitFor(() => expect(switcher()).toHaveTextContent('Nhóm thiết kế'));
  });

  it('joins the project it was invited to, then opens it when it arrives', async () => {
    signedIn('w-me');
    mockApi.accountStatus.mockResolvedValue(fx.signedIn);
    mockApi.projectsInvitations.mockResolvedValue([fx.invitation]);
    render(<App />);
    await waitFor(() => expect(mocks.openProjectHandler).toBeTypeOf('function'));
    await waitFor(() => expect(useProjects.getState().status).toBe('ready'));
    mockApi.appTakeOpenRequest.mockResolvedValueOnce('w-q1');
    act(() => mocks.openProjectHandler!());
    await waitFor(() => expect(mockApi.projectsJoin).toHaveBeenCalledWith('w-q1'));
    await waitFor(() => expect(toastTitles()).toContain('Joining “Kế hoạch Q1”…'));

    // The sync brings it: it opens.
    const q1: Project = { ...fx.sharedProject, id: 'w-q1', name: 'Kế hoạch Q1', code: 'Q1' };
    act(() => mocks.projectsChangedHandler!({ projects: [...fx.accountBoards('w-me'), q1], invitations: [] }));
    await waitFor(() => expect(mockApi.projectsSetCurrent).toHaveBeenCalledWith('w-q1'));
  });

  it('says when this account has no invitation to it', async () => {
    signedIn('w-me');
    mockApi.accountStatus.mockResolvedValue(fx.signedIn);
    mockApi.projectsJoin.mockRejectedValueOnce({ code: 'not_found', message: 'There is no pending invitation to this project for your email address any more.' });
    mockApi.appTakeOpenRequest.mockResolvedValueOnce('w-unknown');
    render(<App />);
    await waitFor(() => expect(toastTitles()).toContain('Could not open the project'));
    const t = useToasts.getState().toasts.find((x) => x.title === 'Could not open the project');
    expect(t?.description).toContain('There is no invitation to this project for');
  });

  it('waits for the sign-in when signed out', async () => {
    mockApi.projectsList.mockResolvedValue([fx.localBoard]);
    mockApi.appTakeOpenRequest.mockResolvedValueOnce('w-q1');
    render(<App />);
    await waitFor(() => expect(toastTitles()).toContain('Sign in to open the project'));
    expect(mockApi.projectsJoin).not.toHaveBeenCalled();
  });
});

describe('invitations', () => {
  it('are not in the boards menu any more: the notification bell has them (src/notifications)', async () => {
    signedIn();
    mockApi.projectsInvitations.mockResolvedValue([fx.invitation]);
    await renderBoard();
    await waitFor(() => expect(useProjects.getState().invitations).toHaveLength(1));
    expect(switcher()).not.toHaveTextContent('invitation');
    const menu = await openMenu();
    expect(within(menu).queryByText(/invited you to/)).toBeNull();
    expect(within(menu).queryByRole('button', { name: 'Join' })).toBeNull();
  });
});

describe('workdesk://projects-changed', () => {
  it('when the current project is gone: back to your board, reloaded, and a toast names the project', async () => {
    useAccount.setState({ status: fx.signedIn });
    mockApi.accountStatus.mockResolvedValue(fx.signedIn);
    mockApi.projectsList.mockResolvedValue(fx.accountBoards('w-design'));
    render(<App />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(switcher()).toHaveTextContent('Nhóm thiết kế'));
    await waitFor(() => expect(mocks.projectsChangedHandler).toBeTypeOf('function'));
    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    await screen.findByRole('complementary', { name: 'Task details' });
    const loads = ownColumnLoads();

    // The owner removed this account from "Nhóm thiết kế": the sync took it away, Rust went back to the personal board.
    act(() => mocks.projectsChangedHandler!({ projects: [fx.personalBoard, fx.ownedProject], invitations: [fx.invitation] }));
    await waitFor(() => expect(switcher()).toHaveTextContent('My board'));
    expect(useToasts.getState().toasts.map((t) => [t.title, t.description])).toEqual([
      ['“Nhóm thiết kế” is no longer here', 'It was deleted, or you are no longer a member. You are back on your own board.'],
    ]);
    await waitFor(() => expect(ownColumnLoads()).toBe(loads + 1));
    // What was open belonged to the other board.
    expect(screen.queryByRole('complementary', { name: 'Task details' })).toBeNull();
    // The new invitation counts on the bell.
    expect(screen.getByRole('button', { name: 'Notifications, 1 new' })).toBeInTheDocument();
  });

  it('other changes update the lists quietly', async () => {
    signedIn('w-web');
    render(<App />);
    await waitFor(() => expect(switcher()).toHaveTextContent('Website relaunch'));
    await waitFor(() => expect(mocks.projectsChangedHandler).toBeTypeOf('function'));
    const loads = mockApi.boardListColumns.mock.calls.length;
    act(() =>
      mocks.projectsChangedHandler!({
        projects: fx.accountBoards('w-web').map((p) => (p.id === 'w-web' ? { ...p, name: 'Website 2027' } : p)),
        invitations: [],
      }),
    );
    expect(switcher()).toHaveTextContent('Website 2027');
    expect(useToasts.getState().toasts).toEqual([]);
    expect(mockApi.boardListColumns.mock.calls.length).toBe(loads);
  });
});

describe('move a task to another project', () => {
  async function openMove() {
    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    fireEvent.click(within(panel).getByRole('button', { name: 'Move to project…' }));
    return screen.findByRole('dialog', { name: 'Move to another board' });
  }

  it('picks another board, moves it there and says the original is in this board’s trash', async () => {
    signedIn();
    await renderBoard();
    const dialog = await openMove();
    const target = within(dialog).getByLabelText('Move to');
    expect(within(target).getAllByRole('option').map((o) => o.textContent)).toEqual(['Website relaunch', 'Nhóm thiết kế']);
    fireEvent.change(target, { target: { value: 'w-design' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Move' }));

    await waitFor(() => expect(mockApi.boardMoveTaskToProject).toHaveBeenCalledWith('k1', 'w-design'));
    expect(screen.queryByRole('complementary', { name: 'Task details' })).toBeNull();
    expect(screen.queryByRole('dialog', { name: 'Move to another board' })).toBeNull();
    expect(useToasts.getState().toasts.map((t) => [t.title, t.description, t.action?.label])).toEqual([
      ['Moved “Sửa lỗi tiếng Việt” to Nhóm thiết kế', 'The original is in this board’s trash.', 'Open'],
    ]);
    // My Board shows every board: it reads them again, and the copy shows there with its project's icon.
    await waitFor(() => expect(mockApi.boardListAllTasks.mock.calls.length).toBeGreaterThan(1));
  });

  it('keeps the task and shows the refusal as it is', async () => {
    signedIn();
    await renderBoard();
    const dialog = await openMove();
    const message = 'That task is in the trash. Restore it before moving it.';
    mockApi.boardMoveTaskToProject.mockRejectedValueOnce({ code: 'invalid', message });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Move' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(message);
    expect(screen.getByRole('complementary', { name: 'Task details' })).toBeInTheDocument();
  });

  it('is not offered in the local profile', async () => {
    useAccount.setState({ status: fx.signedOut });
    await renderBoard();
    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    expect(within(panel).queryByRole('button', { name: 'Move to project…' })).toBeNull();
  });
});
