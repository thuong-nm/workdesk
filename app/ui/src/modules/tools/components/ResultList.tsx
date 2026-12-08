// Rows of results, each a name, a value and its Copy button: the Date, Number Base and UUID tools show their answers
// this way. A row's note (in pencil, after the value) is context that is not copied.
import { CopyButton } from './TextPane';

export interface ResultRow {
  label: string;
  value: string;
  /** Shown after the value, not copied ("of 365", "13 bits"). */
  note?: string;
}

export function ResultList({ rows, label }: { rows: readonly ResultRow[]; label?: string }) {
  return (
    <dl aria-label={label} className="flex max-w-prose flex-col">
      {rows.map((r) => (
        <div key={r.label} className="flex min-h-control-sm flex-wrap items-center gap-x-4 border-b-thin border-ink-faint py-1">
          <dt className="wd-text-pencil-note w-40 shrink-0 text-ink-muted">{r.label}</dt>
          <dd className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2">
            <span className="wd-text-code min-w-0 break-all text-ink">{r.value}</span>
            {r.note && <span className="wd-text-pencil-note text-ink-muted">{r.note}</span>}
          </dd>
          <CopyButton text={r.value} />
        </div>
      ))}
    </dl>
  );
}
