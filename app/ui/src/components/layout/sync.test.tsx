import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { Column, SyncStatus, Task } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const mocks = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { useAccount } = await import('@/stores/account');
const { useApp } = await import('@/stores/app');
const { useBoard } = await import('@/modules/board/store');
const { useToasts } = await import('@/stores/toasts');
const { timeAgo } = await import('@/lib/syncStatus');
const { App } = await import('@/App');

beforeEach(() => {
  resetMockApi();
  useAccount.setState(useAccount.getInitialState(), true);
  useApp.setState(useApp.getInitialState(), true);
  useBoard.setState(useBoard.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

const nav = () => screen.getByRole('navigation', { name: 'Modules' });
const status = (patch: Partial<SyncStatus>): SyncStatus => ({ ...fx.syncIdle(), ...patch });

describe('sidebar sync indicator', () => {
  it('stays out of the way while signed out', async () => {
    render(<App />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(mockApi.accountStatus).toHaveBeenCalled());
    expect(within(nav()).queryByRole('button', { name: /^Sync:/ })).toBeNull();
  });

  it('follows workdesk://sync-status and opens Settings → Account', async () => {
    mockApi.accountStatus.mockResolvedValue(fx.signedIn);
    mockApi.syncStatus.mockResolvedValue(fx.syncIdle());
    render(<App />);
    const indicator = await within(nav()).findByRole('button', { name: 'Sync: Synced just now. Open account settings' });
    expect(indicator).toHaveAttribute('title', 'Sync: Synced just now. Open account settings');
    await waitFor(() => expect(mocks.syncStatusHandler).toBeTypeOf('function'));

    act(() => mocks.syncStatusHandler!(status({ state: 'syncing' })));
    expect(indicator).toHaveAccessibleName('Sync: Syncing. Open account settings');

    act(() => mocks.syncStatusHandler!(status({ state: 'offline', lastError: 'Could not connect.', lastErrorCode: 'offline' })));
    expect(indicator).toHaveAccessibleName('Sync: Offline — changes are kept on this computer. Open account settings');
    expect(within(indicator).getByText('Offline')).toBeInTheDocument();

    act(() => mocks.syncStatusHandler!(status({ state: 'error', lastError: 'The server is having trouble.', lastErrorCode: 'server' })));
    expect(indicator).toHaveAccessibleName('Sync: Error: The server is having trouble. Open account settings');
    expect(indicator).toHaveAttribute('data-sync-state', 'error');

    // Settings were last left on another tab: the indicator still opens Account.
    act(() => useApp.setState({ settingsTab: 'about' }));
    fireEvent.click(indicator);
    const accountTab = screen.getByRole('tab', { name: 'Account' });
    expect(accountTab).toHaveFocus();
    expect(accountTab).toHaveAttribute('aria-selected', 'true');
    expect(await screen.findByText('tram@example.com')).toBeInTheDocument();
    expect(screen.getByText('Error: The server is having trouble.')).toBeInTheDocument();
  });
});

describe('profile switch (workdesk://profile-changed)', () => {
  const accountTask: Task = { ...fx.tasks[1], id: 'a1', title: 'Việc của tài khoản' };

  it('drops the previous board at once, then reloads board data, settings and account status', async () => {
    render(<App />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(mocks.profileChangedHandler).toBeTypeOf('function'));
    act(() => {
      useBoard.getState().select('k1');
      useBoard.getState().setFilter({ assignee: 'p1' });
    });
    await screen.findByRole('complementary', { name: 'Task details' });

    mockApi.boardListTasks.mockResolvedValue([accountTask]);
    mockApi.accountStatus.mockResolvedValue(fx.signedIn);
    mockApi.syncStatus.mockResolvedValue(fx.syncIdle());
    const before = {
      columns: mockApi.boardListColumns.mock.calls.length,
      types: mockApi.boardListTypes.mock.calls.length,
      people: mockApi.boardListPeople.mock.calls.length,
      sources: mockApi.boardListSources.mock.calls.length,
      settings: mockApi.settingsGet.mock.calls.length,
      account: mockApi.accountStatus.mock.calls.length,
      sync: mockApi.syncStatus.mock.calls.length,
    };

    act(() => mocks.profileChangedHandler!());
    // Nothing of the previous database stays on screen while the new one loads.
    expect(screen.queryByText('Sửa lỗi tiếng Việt')).toBeNull();
    expect(screen.queryByRole('complementary', { name: 'Task details' })).toBeNull();

    expect(await screen.findByText('Việc của tài khoản')).toBeInTheDocument();
    expect(mockApi.boardListTasks).toHaveBeenLastCalledWith({});
    expect(mockApi.boardListColumns.mock.calls.length).toBe(before.columns + 1);
    expect(mockApi.boardListTypes.mock.calls.length).toBe(before.types + 1);
    expect(mockApi.boardListPeople.mock.calls.length).toBe(before.people + 1);
    expect(mockApi.boardListSources.mock.calls.length).toBe(before.sources + 1);
    expect(mockApi.settingsGet.mock.calls.length).toBe(before.settings + 1);
    expect(mockApi.accountStatus.mock.calls.length).toBe(before.account + 1);
    expect(mockApi.syncStatus.mock.calls.length).toBe(before.sync + 1);
    expect(useBoard.getState().filter.assignee).toBe('');
    expect(await within(nav()).findByRole('button', { name: /^Sync:/ })).toBeInTheDocument();
  });

  it('ignores answers from the previous database that arrive after the switch', async () => {
    render(<App />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(mocks.profileChangedHandler).toBeTypeOf('function'));

    let late!: (columns: Column[]) => void;
    mockApi.boardListColumns.mockReturnValueOnce(new Promise((resolve) => (late = resolve)));
    act(() => mocks.dataChangedHandler!()); // a reload of the old database is still in flight…
    const accountColumn: Column = { ...fx.columns[0], id: 'ac1', name: 'Account column' };
    mockApi.boardListColumns.mockResolvedValue([accountColumn]);
    mockApi.boardListTasks.mockResolvedValue([{ ...accountTask, columnId: 'ac1', columnName: 'Account column' }]);
    act(() => mocks.profileChangedHandler!()); // …when the app switches database
    expect(await screen.findByText('Việc của tài khoản')).toBeInTheDocument();

    await act(async () => late(fx.columns));
    expect(screen.queryByRole('heading', { name: 'Pending' })).toBeNull();
    expect(screen.getByRole('heading', { name: 'Account column' })).toBeInTheDocument();
    expect(screen.getByText('Việc của tài khoản')).toBeInTheDocument();
  });

  it('drops toast actions that point at the previous database', async () => {
    render(<App />);
    await waitFor(() => expect(mocks.profileChangedHandler).toBeTypeOf('function'));
    act(() => {
      useToasts.getState().push({ title: 'Moved to the trash', action: { label: 'Undo', onClick: () => {} } });
      useToasts.getState().push({ title: 'Plain note' });
    });
    act(() => mocks.profileChangedHandler!());
    expect(useToasts.getState().toasts.map((t) => t.title)).toEqual(['Plain note']);
  });
});

describe('timeAgo', () => {
  it('rounds to words', () => {
    const now = 1_700_000_000_000;
    expect(timeAgo(now - 10_000, now)).toBe('just now');
    expect(timeAgo(now - 60_000, now)).toBe('1 minute ago');
    expect(timeAgo(now - 5 * 60_000, now)).toBe('5 minutes ago');
    expect(timeAgo(now - 3 * 3_600_000, now)).toBe('3 hours ago');
    expect(timeAgo(now - 26 * 3_600_000, now)).toBe('yesterday');
    expect(timeAgo(now - 4 * 86_400_000, now)).toBe('4 days ago');
  });
});
