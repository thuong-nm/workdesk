import type { ReactNode } from 'react';

/** A settings row: title + detail on the left, an action on the right. */
export function SettingsRow({ title, detail, children }: { title: string; detail?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 py-2">
      <div className="min-w-0">
        <p className="wd-text-body-strong text-ink">{title}</p>
        {detail && <div className="wd-text-body text-ink-muted">{detail}</div>}
      </div>
      {children}
    </div>
  );
}
