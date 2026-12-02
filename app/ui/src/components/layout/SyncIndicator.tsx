import { S } from '@/lib/strings';
import { syncDot, syncShort, syncWords, useNow } from '@/lib/syncStatus';
import { useAccount } from '@/stores/account';
import { useApp } from '@/stores/app';
import { Icon } from '@/components/sketch/Icon';
import { StatusDot } from '@/components/ui/Marks';

/**
 * Quiet sync state on the notebook spine (signed in only): a cloud with a status dot and, in the wide sidebar, a
 * pencil note. Opens Settings → Account. Nothing while signed out — the board is simply local then.
 */
export function SyncIndicator() {
  const signedIn = useAccount((s) => !!s.status?.signedIn);
  const sync = useAccount((s) => s.sync);
  const setView = useApp((s) => s.setView);
  const now = useNow();
  if (!signedIn) return null;
  const label = S.sync.indicator(syncWords(sync, now));
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      data-sync-state={sync?.state ?? 'unknown'}
      onClick={() => setView({ kind: 'settings', section: 'account' })}
      className="mb-1 flex w-full items-center gap-3 rounded-sketch-1 px-3 py-1 text-left text-ink hover:bg-surface"
    >
      <span className="relative shrink-0 p-half">
        <Icon name="cloud" />
        <StatusDot color={syncDot(sync)} className="absolute bottom-0 right-0" />
      </span>
      <span className="wd-text-pencil-note hidden truncate text-ink-muted wide:inline">{syncShort(sync)}</span>
    </button>
  );
}
