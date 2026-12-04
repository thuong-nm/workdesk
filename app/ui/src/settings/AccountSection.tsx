import { useEffect, useRef, useState } from 'react';
import { api, toApiError, type AccountStatus } from '@/lib/api';
import { S } from '@/lib/strings';
import { syncDot, syncWords, useNow } from '@/lib/syncStatus';
import { useAccount } from '@/stores/account';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { FieldRow, TextInput, useFieldId } from '@/components/ui/Field';
import { Avatar, StatusDot } from '@/components/ui/Marks';
import { avatarFromFile } from '@/lib/avatarImage';
import { toastError } from '@/stores/toasts';
import { Icon } from '@/components/sketch/Icon';
import { ErrorState, LoadingState } from '@/components/states/States';
import { SettingsRow } from './Row';

/** Wait this long after the last keystroke before asking a server what it offers. */
export const PROVIDERS_DEBOUNCE_MS = 400;

type Providers = 'checking' | 'google' | 'none' | 'offline' | 'server' | 'invalid' | 'empty';

/** The line under the server address (built when shown, so it is in the language in use). */
function providerLine(providers: Exclude<Providers, 'google'>): string {
  const lines: Record<Exclude<Providers, 'google'>, string> = {
    checking: S.account.checking,
    none: S.account.noGoogle,
    offline: S.account.unreachable,
    server: S.account.serverError,
    invalid: S.account.badAddress,
    empty: S.account.enterServer,
  };
  return lines[providers];
}

/** What `url` offers, re-checked (debounced) whenever it changes. Never throws; stale answers are dropped. */
function useProviders(url: string): Providers {
  const [result, setResult] = useState<{ url: string; value: Providers } | null>(null);
  const first = useRef(true);
  useEffect(() => {
    const target = url.trim();
    if (!target) return;
    let live = true;
    const delay = first.current ? 0 : PROVIDERS_DEBOUNCE_MS;
    first.current = false;
    const timer = setTimeout(() => {
      api.accountProviders(target).then(
        (list) => live && setResult({ url: target, value: list.includes('google') ? 'google' : 'none' }),
        (e) => {
          if (!live) return;
          const code = toApiError(e).code;
          setResult({ url: target, value: code === 'offline' ? 'offline' : code === 'invalid' ? 'invalid' : 'server' });
        },
      );
    }, delay);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [url]);
  if (!url.trim()) return 'empty';
  return result && result.url === url.trim() ? result.value : 'checking';
}

/** The browser is open on Google's page: say so, offer Cancel. */
function WaitingForBrowser() {
  const phase = useAccount((s) => s.phase);
  const cancel = useAccount((s) => s.cancelSignIn);
  const cancelling = phase === 'cancelling';
  return (
    <div className="sketchy flex items-start gap-3 rounded-sketch-2 bg-surface p-4">
      <Icon name="external" className="mt-half" />
      <div role="status" className="min-w-0 flex-1">
        <p className="wd-text-body-strong text-ink">{S.account.waitingTitle}</p>
        <p className="wd-text-body text-ink-muted">{S.account.waitingDetail}</p>
      </div>
      <Button size="sm" disabled={cancelling} onClick={() => void cancel()}>
        {cancelling ? S.account.cancelling : S.common.cancel}
      </Button>
    </div>
  );
}

/** First sign-in of this account here, and this computer has data: copy it into the account or not. */
function ImportQuestion() {
  const ask = useAccount((s) => s.ask);
  const phase = useAccount((s) => s.phase);
  const finish = useAccount((s) => s.finishSignIn);
  const ref = useRef<HTMLDivElement>(null);
  const titleId = useFieldId('import-title');
  // The question appears while the user is in the browser: bring focus (and the screen reader) to it.
  useEffect(() => ref.current?.focus(), []);
  if (!ask) return null;
  const busy = phase === 'finishing';
  return (
    <div ref={ref} tabIndex={-1} role="group" aria-labelledby={titleId} className="sketchy flex flex-col gap-2 rounded-sketch-2 bg-surface p-4">
      <p id={titleId} className="wd-text-body-strong text-ink">
        {S.account.importTitle(ask.user.email)}
      </p>
      <p className="wd-text-body text-ink">{S.account.importDetail(ask.localSummary)}</p>
      <p className="wd-text-body text-ink-muted">{S.account.importKeep}</p>
      <p role="status" className="wd-text-caption text-ink-muted">
        {busy ? S.account.finishing : ''}
      </p>
      <div className="flex flex-wrap justify-end gap-3">
        <Button disabled={busy} onClick={() => void finish(false)}>
          {S.account.startFresh}
        </Button>
        <Button variant="primary" disabled={busy} onClick={() => void finish(true)}>
          {S.account.copy}
        </Button>
      </div>
    </div>
  );
}

function SignInError() {
  const error = useAccount((s) => s.signInError);
  if (!error) return null;
  return (
    <p role="alert" className="wd-text-body text-danger">
      {error}
    </p>
  );
}

/** Signed out: server address, "Sign in with Google" when that server offers it. */
function SignedOut({ status }: { status: AccountStatus }) {
  const draft = useAccount((s) => s.serverDraft);
  const setDraft = useAccount((s) => s.setServerDraft);
  const phase = useAccount((s) => s.phase);
  const signIn = useAccount((s) => s.signIn);
  const url = draft ?? status.serverUrl;
  const providers = useProviders(url);
  const id = useFieldId('server');
  const waiting = phase === 'waiting' || phase === 'cancelling';

  return (
    <div className="flex flex-col gap-3">
      <p className="wd-text-body text-ink-muted">{S.account.intro}</p>
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (providers === 'google' && !waiting) void signIn(url.trim());
        }}
      >
        <FieldRow label={S.account.server} htmlFor={id}>
          <TextInput
            id={id}
            type="url"
            inputMode="url"
            autoComplete="url"
            spellCheck={false}
            value={url}
            disabled={waiting}
            onChange={(e) => setDraft(e.target.value)}
          />
        </FieldRow>
        {providers !== 'google' && (
          <p role="status" className="wd-text-caption text-ink-muted">
            {providerLine(providers)}
          </p>
        )}
        {waiting ? (
          <WaitingForBrowser />
        ) : (
          providers === 'google' && (
            <div>
              <Button type="submit" variant="primary">
                {S.account.signInGoogle}
              </Button>
            </div>
          )
        )}
        <SignInError />
      </form>
    </div>
  );
}

/**
 * The account's picture (D121): its Google picture, or one it uploads (cropped to a square, 96×96); shown on its tasks
 * in every project. Uploading or going back to the Google picture saves at once and syncs.
 */
function PictureRow({ user }: { user: NonNullable<AccountStatus['user']> }) {
  const setAvatar = useAccount((s) => s.setAvatar);
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const run = async (avatar: string | null) => {
    setBusy(true);
    await setAvatar(avatar);
    setBusy(false);
  };
  const pick = async (file: File | undefined) => {
    if (!file) return;
    let avatar: string;
    try {
      avatar = await avatarFromFile(file);
    } catch {
      toastError(S.account.pictureFailed, { message: S.account.pictureNotImage });
      return;
    }
    await run(avatar);
  };
  return (
    <SettingsRow
      title={S.account.picture}
      detail={
        <span className="flex items-center gap-3">
          <Avatar person={{ name: user.name || user.email, avatar: user.avatar }} className="size-12" />
          <span>
            {S.account.pictureHint}
            {/* Google's picture is taken at sign-in: an account signed in before 1.5 has none until it signs in again. */}
            {!user.avatar && <> {S.account.pictureAfterSignIn}</>}
          </span>
        </span>
      }
    >
      <div className="flex flex-col items-end gap-2">
        <input
          ref={input}
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif"
          className="sr-only"
          tabIndex={-1}
          aria-hidden
          onChange={(e) => {
            void pick(e.target.files?.[0]);
            e.target.value = '';
          }}
        />
        <Button disabled={busy} onClick={() => input.current?.click()}>
          {S.account.uploadPicture}
        </Button>
        {user.avatarCustom && (
          <Button variant="quiet" disabled={busy} onClick={() => void run(null)}>
            {S.account.useGooglePicture}
          </Button>
        )}
      </div>
    </SettingsRow>
  );
}

/** Signed in: who, their picture, sync state in words, Sync now, Sign out (with a confirmation). */
function SignedIn({ status }: { status: AccountStatus }) {
  const sync = useAccount((s) => s.sync);
  const phase = useAccount((s) => s.phase);
  const syncRequested = useAccount((s) => s.syncRequested);
  const now = useNow();
  const [confirming, setConfirming] = useState(false);
  const [signingOut, setSigningOut] = useState(false);
  const user = status.user;
  const words = syncWords(sync, now);
  const needsSignIn = sync?.state === 'signedOut';
  const waiting = phase === 'waiting' || phase === 'cancelling';

  const signOut = async () => {
    setSigningOut(true);
    const done = await useAccount.getState().signOut();
    setSigningOut(false);
    if (done) setConfirming(false);
  };

  return (
    <div className="flex flex-col">
      <SettingsRow
        title={S.account.signedInAs}
        detail={
          user && (
            <span className="break-all">
              <span className="wd-text-body-strong text-ink">{user.email}</span>
              {user.name && user.name !== user.email && ` (${user.name})`}
            </span>
          )
        }
      >
        <Button onClick={() => setConfirming(true)}>{S.account.signOut}</Button>
      </SettingsRow>
      {user && <PictureRow user={user} />}
      <SettingsRow
        title={S.account.sync}
        detail={
          // Not a live region: background syncs run every minute and would keep interrupting a screen reader.
          <div>
            <p className="flex items-center gap-2">
              <StatusDot color={syncDot(sync)} />
              <span className={sync?.state === 'error' ? 'text-danger' : undefined}>{words}</span>
            </p>
            {sync && sync.pending > 0 && <p>{S.account.pending(sync.pending)}</p>}
          </div>
        }
      >
        {needsSignIn ? (
          <Button disabled={waiting} onClick={() => void useAccount.getState().signIn(status.serverUrl)}>
            {S.account.signInAgain}
          </Button>
        ) : (
          <Button disabled={syncRequested} onClick={() => void useAccount.getState().syncNow()}>
            {S.account.syncNow}
          </Button>
        )}
      </SettingsRow>
      {waiting && <WaitingForBrowser />}
      <SignInError />
      {!status.rememberSignIn && <p className="wd-text-caption mt-2 text-ink-muted">{S.account.notRemembered}</p>}
      {confirming && (
        <Dialog
          title={S.account.signOutTitle}
          onClose={() => !signingOut && setConfirming(false)}
          footer={
            <>
              <Button disabled={signingOut} onClick={() => setConfirming(false)}>
                {S.common.cancel}
              </Button>
              <Button disabled={signingOut} onClick={() => void signOut()}>
                {signingOut ? S.account.signingOut : S.account.signOut}
              </Button>
            </>
          }
        >
          <p className="wd-text-body text-ink">{S.account.signOutDetail}</p>
        </Dialog>
      )}
    </div>
  );
}

/** Settings → Account: sign in with Google, copy local data on first sign-in, sync state, sign out. */
export function AccountSection() {
  const status = useAccount((s) => s.status);
  const error = useAccount((s) => s.statusError);
  const phase = useAccount((s) => s.phase);
  const load = useAccount((s) => s.load);

  useEffect(() => {
    if (!useAccount.getState().status) void load();
  }, [load]);

  if (!status) {
    if (error) return <ErrorState title={S.account.loadFailed} error={error} onRetry={() => void load()} className="py-4" />;
    return <LoadingState className="py-4" />;
  }
  if (phase === 'askImport' || phase === 'finishing') return <ImportQuestion />;
  return status.signedIn ? <SignedIn status={status} /> : <SignedOut status={status} />;
}
