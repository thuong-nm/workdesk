import { S } from '@/lib/strings';
import { clamp } from './Options';
import { PaneButton } from './TextPane';

/**
 * A long job's progress (hashing or compressing a file): its label with the percentage, Cancel, and a bar. Screen
 * readers hear it politely, in steps of 10 %, not at every percent.
 */
export function Progress({ label, fraction, onCancel }: { label: (pct: number) => string; fraction: number; onCancel: () => void }) {
  const pct = Math.floor(clamp(fraction, 0, 1) * 100);
  return (
    <div className="flex max-w-prose flex-col gap-1">
      <div className="flex min-h-control-sm items-center gap-2">
        <span aria-hidden className="wd-text-body text-ink">
          {label(pct)}
        </span>
        <span role="status" className="sr-only">
          {label(Math.floor(pct / 10) * 10)}
        </span>
        <div className="ml-auto">
          <PaneButton onClick={onCancel}>{S.common.cancel}</PaneButton>
        </div>
      </div>
      <div
        role="progressbar"
        aria-label={label(pct)}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={pct}
        className="h-1h overflow-hidden rounded-swash border-thin border-ink-faint bg-surface-sunken"
      >
        <div className="h-full bg-primary" style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}
