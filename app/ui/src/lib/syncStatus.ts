// Sync status in words and dots, shared by Settings → Account and the sidebar indicator.
import { useEffect, useState } from 'react';
import type { Color, SyncState, SyncStatus } from './api';
import { S } from './strings';

/** "just now", "3 minutes ago", "2 hours ago", "yesterday", "4 days ago". */
export function timeAgo(ms: number, now: number): string {
  const seconds = Math.max(0, Math.round((now - ms) / 1000));
  if (seconds < 45) return S.time.justNow;
  const minutes = Math.max(1, Math.round(seconds / 60));
  if (minutes < 60) return S.time.minutesAgo(minutes);
  const hours = Math.round(minutes / 60);
  if (hours < 24) return S.time.hoursAgo(hours);
  return S.time.daysAgo(Math.round(hours / 24));
}

/** The sync state as a sentence ("Synced 2 minutes ago", "Offline — changes are kept on this computer" …). */
export function syncWords(sync: SyncStatus | null, now: number): string {
  if (!sync) return S.sync.loading;
  switch (sync.state) {
    case 'idle':
      return sync.lastSyncAt ? S.sync.synced(timeAgo(sync.lastSyncAt, now)) : S.sync.notYet;
    case 'syncing':
      return S.sync.syncing;
    case 'offline':
      return S.sync.offline;
    case 'error':
      return S.sync.error(sync.lastError ?? S.sync.errorFallback);
    case 'signedOut':
      return S.sync.signedOut;
    case 'disabled':
      return S.sync.disabled;
    default:
      return sync.lastError ?? S.sync.loading;
  }
}

/** One or two words for the sidebar. */
export function syncShort(sync: SyncStatus | null): string {
  return (sync && S.sync.short[sync.state]) || S.account.sync;
}

/** Status dot colour (palette role) for each state. */
export const SYNC_DOT: Record<SyncState, Color> = {
  idle: 'green',
  syncing: 'blue',
  offline: 'pencil',
  error: 'red',
  signedOut: 'red',
  disabled: 'pencil',
};

export const syncDot = (sync: SyncStatus | null): Color => (sync && SYNC_DOT[sync.state]) || 'pencil';

/** `Date.now()`, refreshed every `intervalMs` (relative times stay current). */
export function useNow(intervalMs = 30_000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(id);
  }, [intervalMs]);
  return now;
}
