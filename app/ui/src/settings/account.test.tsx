import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { SignInResult, SyncStatus } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
// jsdom has no canvas: the picture is "resized" to a fixed data URL.
vi.mock('@/lib/avatarImage', () => ({ avatarFromFile: vi.fn(async () => 'data:image/webp;base64,UklGRg==') }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { useAccount } = await import('@/stores/account');
const { useToasts } = await import('@/stores/toasts');
const { AccountSection } = await import('./AccountSection');

beforeEach(() => {
  resetMockApi();
  useAccount.setState(useAccount.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const googleButton = () => screen.queryByRole('button', { name: 'Sign in with Google' });
const findGoogleButton = () => screen.findByRole('button', { name: 'Sign in with Google' });

describe('Settings → Account, signed out', () => {
  it('prefills the server address and shows Google sign-in when the server offers it', async () => {
    render(<AccountSection />);
    expect(await findGoogleButton()).toBeInTheDocument();
    expect(screen.getByLabelText('Server address')).toHaveValue(fx.SERVER);
    expect(mockApi.accountProviders).toHaveBeenCalledWith(fx.SERVER);
  });

  it('shows no button when the server offers no Google sign-in', async () => {
    mockApi.accountProviders.mockResolvedValue([]);
    render(<AccountSection />);
    expect(await screen.findByText("This server doesn't offer Google sign-in.")).toBeInTheDocument();
    expect(googleButton()).toBeNull();
  });

  it('shows no button when the server cannot be reached', async () => {
    mockApi.accountProviders.mockRejectedValue({ code: 'offline', message: 'Could not connect.' });
    render(<AccountSection />);
    expect(await screen.findByText("Can't reach this server. Check the address and your connection.")).toBeInTheDocument();
    expect(googleButton()).toBeNull();
  });

  it('asks the new server again once typing stops', async () => {
    mockApi.accountProviders.mockImplementation(async (url) => (url.includes('other') ? [] : ['google']));
    render(<AccountSection />);
    await findGoogleButton();
    const field = screen.getByLabelText('Server address');
    fireEvent.change(field, { target: { value: 'https://ot' } });
    fireEvent.change(field, { target: { value: 'https://other.example' } });
    expect(googleButton()).toBeNull();
    expect(screen.getByText('Checking the server…')).toBeInTheDocument();
    expect(await screen.findByText("This server doesn't offer Google sign-in.")).toBeInTheDocument();
    expect(mockApi.accountProviders).toHaveBeenCalledTimes(2);
    expect(mockApi.accountProviders).toHaveBeenLastCalledWith('https://other.example');
  });

  it('signs in: waits for the browser, then shows the account', async () => {
    const wait = deferred<SignInResult>();
    mockApi.accountSignInGoogle.mockReturnValue(wait.promise);
    render(<AccountSection />);
    fireEvent.click(await findGoogleButton());
    expect(mockApi.accountSignInGoogle).toHaveBeenCalledWith(fx.SERVER);
    expect(await screen.findByText('Finish signing in in your browser…')).toBeInTheDocument();
    expect(googleButton()).toBeNull();
    expect(screen.getByLabelText('Server address')).toBeDisabled();

    mockApi.syncStatus.mockResolvedValue(fx.syncIdle());
    await act(async () => wait.resolve({ kind: 'signedIn', status: fx.signedIn }));
    expect(await screen.findByText('tram@example.com')).toBeInTheDocument();
    expect(await screen.findByText('Synced just now')).toBeInTheDocument();
    expect(screen.queryByText('Finish signing in in your browser…')).toBeNull();
  });

  it.each([
    ['Copy to my account', true],
    ["Start with the account's data", false],
  ])('asks whether to copy this computer\'s data; "%s" → importLocal %s', async (choice, importLocal) => {
    mockApi.accountSignInGoogle.mockResolvedValue({
      kind: 'askImport',
      user: fx.user,
      localSummary: { tasks: 12, notes: 4, drawings: 0, columns: 5, types: 3, people: 1 },
    });
    render(<AccountSection />);
    fireEvent.click(await findGoogleButton());
    const question = await screen.findByRole('group', { name: /Copy the data on this computer into your account\?/ });
    expect(question).toHaveTextContent('This computer has 12 tasks, 4 notes, 5 columns, 3 types and 1 person.');
    expect(question).toHaveFocus();
    expect(mockApi.accountFinishSignIn).not.toHaveBeenCalled();

    fireEvent.click(within(question).getByRole('button', { name: choice }));
    expect(mockApi.accountFinishSignIn).toHaveBeenCalledWith(importLocal);
    expect(await screen.findByText('tram@example.com')).toBeInTheDocument();
  });

  it('cancels a sign-in that is waiting for the browser', async () => {
    const wait = deferred<SignInResult>();
    mockApi.accountSignInGoogle.mockReturnValue(wait.promise);
    mockApi.accountCancelSignIn.mockImplementation(async () => {
      wait.reject({ code: 'cancelled', message: 'Sign-in was cancelled.' });
      return null;
    });
    render(<AccountSection />);
    fireEvent.click(await findGoogleButton());
    fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
    expect(mockApi.accountCancelSignIn).toHaveBeenCalledTimes(1);
    expect(await findGoogleButton()).toBeInTheDocument();
    expect(screen.queryByText('Finish signing in in your browser…')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says why sign-in failed and lets you try again', async () => {
    mockApi.accountSignInGoogle.mockRejectedValue({ code: 'auth', message: 'Google did not accept the sign-in. Try again.' });
    render(<AccountSection />);
    fireEvent.click(await findGoogleButton());
    expect(await screen.findByRole('alert')).toHaveTextContent('Google did not accept the sign-in. Try again.');
    expect(googleButton()).toBeEnabled();
  });
});

describe('Settings → Account, signed in', () => {
  beforeEach(() => {
    mockApi.accountStatus.mockResolvedValue(fx.signedIn);
  });

  it('shows the email, the sync state in words and pending changes; Sync now syncs', async () => {
    mockApi.syncStatus.mockResolvedValue({ ...fx.syncIdle(Date.now() - 2 * 60_000), pending: 3 });
    render(<AccountSection />);
    expect(await screen.findByText('tram@example.com')).toBeInTheDocument();
    expect(await screen.findByText('Synced 2 minutes ago')).toBeInTheDocument();
    expect(screen.getByText('3 changes waiting to sync')).toBeInTheDocument();
    expect(screen.queryByText(/won't be remembered/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Sync now' }));
    await waitFor(() => expect(mockApi.syncNow).toHaveBeenCalledTimes(1));
  });

  it.each<[Partial<SyncStatus>, string]>([
    [{ state: 'syncing' }, 'Syncing…'],
    [{ state: 'offline', lastError: 'Could not connect.', lastErrorCode: 'offline' }, 'Offline — changes are kept on this computer'],
    [{ state: 'error', lastError: 'The server is having trouble.', lastErrorCode: 'server' }, 'Error: The server is having trouble.'],
  ])('describes %o as "%s"', async (patch, words) => {
    mockApi.syncStatus.mockResolvedValue({ ...fx.syncIdle(), ...patch });
    render(<AccountSection />);
    expect(await screen.findByText(words)).toBeInTheDocument();
    expect(screen.queryByText(/waiting to sync/)).toBeNull();
  });

  it('says when sign-in will not be remembered (no keychain)', async () => {
    mockApi.accountStatus.mockResolvedValue({ ...fx.signedIn, rememberSignIn: false });
    render(<AccountSection />);
    expect(await screen.findByText(/sign-in won't be remembered after you close Workdesk/)).toBeInTheDocument();
  });

  it('signs out after a confirmation that the data stays on this computer', async () => {
    render(<AccountSection />);
    fireEvent.click(await screen.findByRole('button', { name: 'Sign out' }));
    let dialog = screen.getByRole('dialog', { name: 'Sign out?' });
    expect(dialog).toHaveTextContent("The account's data stays on this computer and comes back when you sign in again.");
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(mockApi.accountSignOut).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Sign out' }));
    dialog = screen.getByRole('dialog', { name: 'Sign out?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Sign out' }));
    await waitFor(() => expect(mockApi.accountSignOut).toHaveBeenCalledTimes(1));
    expect(await findGoogleButton()).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByText('tram@example.com')).toBeNull();
  });
});

describe('Settings → Account, the picture (D121)', () => {
  it('uploads a picture and syncs it', async () => {
    mockApi.accountStatus.mockResolvedValue(fx.signedIn);
    render(<AccountSection />);
    const upload = await screen.findByRole('button', { name: 'Upload a picture…' });
    expect(screen.queryByRole('button', { name: 'Use my Google picture' })).toBeNull();
    expect(upload).toBeEnabled();
    const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
    fireEvent.change(input, { target: { files: [new File(['x'], 'me.png', { type: 'image/png' })] } });
    await waitFor(() => expect(mockApi.accountSetAvatar).toHaveBeenCalledWith('data:image/webp;base64,UklGRg=='));
    await waitFor(() => expect(mockApi.syncNow).toHaveBeenCalled());
    expect(await screen.findByRole('button', { name: 'Use my Google picture' })).toBeInTheDocument();
  });

  it('goes back to the Google picture', async () => {
    mockApi.accountStatus.mockResolvedValue({ ...fx.signedIn, user: { ...fx.user, avatar: 'data:image/webp;base64,UklGRg==', avatarCustom: true } });
    render(<AccountSection />);
    fireEvent.click(await screen.findByRole('button', { name: 'Use my Google picture' }));
    await waitFor(() => expect(mockApi.accountRemoveAvatar).toHaveBeenCalled());
  });
});
