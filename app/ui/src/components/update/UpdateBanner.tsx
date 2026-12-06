import { S } from '@/lib/strings';
import { useUpdater } from '@/stores/updater';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';

/** "Workdesk x.y.z is ready — Restart now / Later": asks before restarting into a downloaded update. */
export function UpdateBanner() {
  const phase = useUpdater((s) => s.phase);
  const info = useUpdater((s) => s.info);
  const postponed = useUpdater((s) => s.postponed);
  if (!info || (phase !== 'ready' && phase !== 'installing') || postponed === info.version) return null;
  const installing = phase === 'installing';
  return (
    <div
      role="dialog"
      aria-label={S.update.ready(info.version)}
      className="sketchy shadow-float slide-in-right fixed bottom-4 right-4 z-40 flex w-dialog max-w-full flex-col gap-2 rounded-sketch-4 bg-surface p-4 text-ink"
    >
      <div className="flex items-center gap-2">
        <Icon name="update" />
        <p className="wd-text-section-title">
          <span className="mark-under">{S.update.ready(info.version)}</span>
        </p>
      </div>
      <p className="wd-text-body text-ink-muted">{S.update.readyDetail}</p>
      {info.notes && <p className="wd-text-body max-h-24 overflow-auto whitespace-pre-wrap text-ink">{info.notes}</p>}
      <div className="mt-1 flex justify-end gap-3">
        <Button variant="quiet" className="wd-text-label px-3" disabled={installing} onClick={() => useUpdater.getState().later()}>
          {S.update.later}
        </Button>
        <Button disabled={installing} onClick={() => void useUpdater.getState().install()}>
          <span className="mark-under">{installing ? S.update.restarting : S.update.restartNow}</span>
        </Button>
      </div>
    </div>
  );
}
