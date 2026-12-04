import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { useToasts } = await import('@/stores/toasts');
const { useLocale, initLocale } = await import('@/stores/locale');
const { applyLocale } = await import('@/lib/i18n');
const { BackgroundSection } = await import('./BackgroundSection');

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useToasts.setState({ toasts: [] });
});

const toggle = (name: string) => screen.getByRole('switch', { name });

describe('Settings → Background & notifications', () => {
  it('shows this computer’s settings and saves each switch', async () => {
    render(<BackgroundSection />);
    expect(await screen.findByRole('switch', { name: 'Keep running in the background when the window is closed' })).toBeChecked();
    expect(toggle('Start Workdesk when you sign in to the computer')).not.toBeChecked();
    const group = screen.getByRole('group', { name: 'System notifications' });
    expect(within(group).getAllByRole('switch').map((s) => [s.getAttribute('aria-label'), s.getAttribute('aria-checked')])).toEqual([
      ['General', 'true'],
      ['Project invitations', 'true'],
      ['Due tasks', 'true'],
    ]);

    fireEvent.click(toggle('Start Workdesk when you sign in to the computer'));
    expect(toggle('Start Workdesk when you sign in to the computer')).toBeChecked();
    await waitFor(() => expect(mockApi.backgroundSet).toHaveBeenCalledWith({ autostart: true }));
    fireEvent.click(within(group).getByRole('switch', { name: 'Due tasks' }));
    await waitFor(() => expect(mockApi.backgroundSet).toHaveBeenLastCalledWith({ notifyDue: false }));
    expect(within(group).getByRole('switch', { name: 'Due tasks' })).not.toBeChecked();
  });

  it('hides "start with the computer" where this build cannot', async () => {
    mockApi.backgroundGet.mockResolvedValue({ ...fx.background, autostartAvailable: false });
    render(<BackgroundSection />);
    await screen.findByRole('switch', { name: 'Keep running in the background when the window is closed' });
    expect(screen.queryByRole('switch', { name: 'Start Workdesk when you sign in to the computer' })).toBeNull();
  });

  it('puts a switch back and says so when saving fails', async () => {
    mockApi.backgroundSet.mockRejectedValue({ code: 'storage', message: 'The database is locked.' });
    render(<BackgroundSection />);
    const keep = await screen.findByRole('switch', { name: 'Keep running in the background when the window is closed' });
    fireEvent.click(keep);
    await waitFor(() => expect(keep).toBeChecked());
    expect(useToasts.getState().toasts).toMatchObject([{ title: 'Could not save the setting', description: 'The database is locked.', variant: 'error' }]);
  });

  it('offers to try again when the settings cannot be read', async () => {
    mockApi.backgroundGet.mockRejectedValueOnce({ code: 'storage', message: 'The database is locked.' });
    render(<BackgroundSection />);
    expect(await screen.findByText("Couldn't read these settings.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('switch', { name: 'Keep running in the background when the window is closed' })).toBeChecked();
  });
});

describe('the language of system notifications', () => {
  it('is told to Rust at start and whenever the language changes', () => {
    initLocale();
    expect(mockApi.appSetLocale).toHaveBeenLastCalledWith('en');
    act(() => useLocale.getState().setPref('vi'));
    expect(mockApi.appSetLocale).toHaveBeenLastCalledWith('vi');
    act(() => useLocale.getState().setPref('system'));
    expect(mockApi.appSetLocale).toHaveBeenLastCalledWith('en');
    applyLocale('en');
  });
});
