import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useUpdater, FIRST_CHECK_DELAY_MS, CHECK_INTERVAL_MS } = await import('@/stores/updater');
const { useToasts } = await import('@/stores/toasts');
const { useApp } = await import('@/stores/app');
const { UpdateBanner } = await import('./UpdateBanner');
const { UpdateScheduler } = await import('./UpdateScheduler');
const { AboutSection } = await import('@/settings/AboutSection');

const supported = { supported: true, currentVersion: '0.1.0', reason: null };
const info = { version: '0.2.0', currentVersion: '0.1.0', date: null, notes: 'Faster board.' };

beforeEach(() => {
  resetMockApi();
  useUpdater.setState(useUpdater.getInitialState(), true);
  useUpdater.setState({ support: supported });
  useApp.setState(useApp.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

describe('updater store', () => {
  it('reports up to date', async () => {
    await useUpdater.getState().check({ manual: true });
    expect(useUpdater.getState().phase).toBe('upToDate');
    expect(mockApi.updateDownload).not.toHaveBeenCalled();
  });

  it('downloads in the background, then waits for the user (no automatic restart)', async () => {
    mockApi.updateCheck.mockResolvedValue(info);
    mockApi.updateDownload.mockImplementation(async (onProgress) => {
      onProgress({ downloaded: 50, total: 100 });
      return '0.2.0';
    });
    await useUpdater.getState().check();
    expect(useUpdater.getState().phase).toBe('ready');
    expect(useUpdater.getState().progress).toEqual({ downloaded: 50, total: 100 });
    expect(mockApi.updateInstall).not.toHaveBeenCalled();
    await useUpdater.getState().check(); // later automatic checks don't re-download
    expect(mockApi.updateCheck).toHaveBeenCalledTimes(1);
  });

  it('keeps automatic failures quiet and reports manual ones', async () => {
    mockApi.updateCheck.mockRejectedValue({ code: 'update_failed', message: "Can't reach the update server." });
    await useUpdater.getState().check();
    expect(useUpdater.getState().phase).toBe('error');
    expect(useToasts.getState().toasts).toHaveLength(0);
    await useUpdater.getState().check({ manual: true });
    expect(useToasts.getState().toasts[0].description).toBe("Can't reach the update server.");
  });

  it('never checks on builds that cannot update', async () => {
    useUpdater.setState({ support: { supported: false, currentVersion: '0.1.0', reason: 'Dev build' } });
    await useUpdater.getState().check({ manual: true });
    expect(mockApi.updateCheck).not.toHaveBeenCalled();
  });
});

describe('update UI', () => {
  it('asks "Restart now / Later" once the update is ready', async () => {
    useUpdater.setState({ phase: 'ready', info });
    mockApi.updateInstall.mockReturnValue(new Promise(() => {}));
    const { rerender } = render(<UpdateBanner />);
    expect(screen.getByText('Workdesk 0.2.0 is ready')).toBeInTheDocument();
    expect(screen.getByText('Faster board.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Restart now' }));
    await waitFor(() => expect(mockApi.updateInstall).toHaveBeenCalled());
    act(() => useUpdater.setState({ phase: 'ready' }));
    fireEvent.click(screen.getByRole('button', { name: 'Later' }));
    rerender(<UpdateBanner />);
    expect(screen.queryByText('Workdesk 0.2.0 is ready')).toBeNull();
  });

  it('About explains why a build cannot update itself', () => {
    useUpdater.setState({ support: { supported: false, currentVersion: '0.1.0', reason: "Development builds don't update themselves." } });
    render(<AboutSection />);
    expect(screen.getByText("Development builds don't update themselves.")).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Check for updates' })).toBeNull();
    expect(screen.queryByRole('switch')).toBeNull();
  });

  it('About checks on demand and toggles automatic updates', async () => {
    render(<AboutSection />);
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText('Workdesk 0.1.0 is up to date.')).toBeInTheDocument();
    const toggle = screen.getByRole('switch', { name: 'Update automatically' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toggle);
    await waitFor(() => expect(mockApi.settingsSet).toHaveBeenCalledWith('autoUpdate', 'false'));
  });

  it('schedules the first automatic check ~10 s after start, then every 6 h', async () => {
    vi.useFakeTimers();
    try {
      mockApi.updateSupport.mockResolvedValue(supported);
      useApp.setState({ settings: { autoUpdate: null } });
      render(<UpdateScheduler />);
      await vi.advanceTimersByTimeAsync(FIRST_CHECK_DELAY_MS - 100);
      expect(mockApi.updateCheck).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(200);
      expect(mockApi.updateCheck).toHaveBeenCalledTimes(1);
      useUpdater.setState({ phase: 'upToDate' });
      await vi.advanceTimersByTimeAsync(CHECK_INTERVAL_MS);
      expect(mockApi.updateCheck).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it('does not schedule checks when automatic updates are off', async () => {
    vi.useFakeTimers();
    try {
      mockApi.updateSupport.mockResolvedValue(supported);
      useApp.setState({ settings: { autoUpdate: 'false' } });
      render(<UpdateScheduler />);
      await vi.advanceTimersByTimeAsync(FIRST_CHECK_DELAY_MS * 2);
      expect(mockApi.updateCheck).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });
});
