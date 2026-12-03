import { memo, useEffect, useId, useMemo, useRef, useState } from 'react';
import type { TrashItem } from '@/modules/types';
import { cn } from '@/lib/cn';
import { sketchRadius } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { timeAgo, useNow } from '@/lib/syncStatus';
import { stripMarkdown } from '@/modules/notes/text';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { MarkdownView } from '@/components/editor';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { itemKey, trashSources, useTrash, visibleItems, type TrashKind } from './store';

/** A kind filter: its name and how many of it are in the trash, the chosen one on a swash (like the view tabs). */
function KindChip({ label, count, active, onClick }: { label: string; count: number; active: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={active}
      aria-label={S.trashView.chip(label, count)}
      onClick={onClick}
      className={cn('wd-text-label flex items-center gap-1 px-2 py-1', active ? 'text-ink' : 'text-ink-muted hover:text-ink')}
    >
      <span className={cn('rounded-swash px-1', active && 'bg-highlight-yellow text-on-highlight')}>{label}</span>
      <span className="wd-text-pencil-note text-ink-muted">{count}</span>
    </button>
  );
}

interface RowProps {
  item: TrashItem;
  icon: IconName;
  now: number;
  busy: boolean;
  onPurge: (item: TrashItem) => void;
}

/** One trashed item: kind icon, title, a line of its text, where it was and when it went. Opens to a read-only preview. */
const TrashRow = memo(function TrashRow({ item, icon, now, busy, onPurge }: RowProps) {
  const [open, setOpen] = useState(false);
  const previewId = useId();
  const restore = useTrash((s) => s.restore);
  const snippet = useMemo(() => stripMarkdown(item.body.slice(0, 2000)), [item.body]);
  return (
    <li className={cn('sketchy bg-surface p-3', sketchRadius(itemKey(item)))}>
      <div className="flex items-start gap-3">
        <Icon name={icon} className="mt-half shrink-0 text-ink" />
        <button
          type="button"
          aria-expanded={open}
          aria-controls={previewId}
          onClick={() => setOpen((v) => !v)}
          className="min-w-0 flex-1 text-left"
        >
          <span className="wd-text-card-title block truncate text-ink">{item.title}</span>
          <span className="wd-text-caption block truncate text-ink-muted">{snippet || S.trashView.noText}</span>
          <span className="wd-text-caption mt-half block truncate text-ink-muted">
            {item.origin} · {S.trashView.trashed(timeAgo(item.trashedAt, now))}
          </span>
        </button>
        <div className="flex shrink-0 items-center gap-2">
          <Button size="sm" disabled={busy} aria-label={S.trashView.restoreOf(item.title)} onClick={() => void restore(item)}>
            <Icon name="restore" className="size-4" />
            {S.trashView.restore}
          </Button>
          <Button size="sm" variant="danger" disabled={busy} aria-label={S.trashView.purgeOf(item.title)} onClick={() => onPurge(item)}>
            {S.trashView.purge}
          </Button>
        </div>
      </div>
      {open && (
        <div id={previewId} className="ml-8 mt-3 border-t-thin border-dashed border-ink-faint pt-3">
          {item.body.trim() ? <MarkdownView source={item.body} /> : <p className="wd-text-body text-ink-muted">{S.trashView.noText}</p>}
        </div>
      )}
    </li>
  );
});

/**
 * Everything in the trash in one place — every board's tasks and the notes — newest first, with kind chips and a
 * search. "Empty trash" deletes exactly what the filter shows. The kinds come from the modules' trash sources.
 */
export function TrashView() {
  const status = useTrash((s) => s.status);
  const error = useTrash((s) => s.error);
  const items = useTrash((s) => s.items);
  const failed = useTrash((s) => s.failed);
  const kind = useTrash((s) => s.kind);
  const search = useTrash((s) => s.search);
  const busy = useTrash((s) => s.busy);
  const load = useTrash((s) => s.load);
  const setKind = useTrash((s) => s.setKind);
  const setSearch = useTrash((s) => s.setSearch);
  const purge = useTrash((s) => s.purge);
  const empty = useTrash((s) => s.empty);
  const [purging, setPurging] = useState<TrashItem | null>(null);
  const [emptying, setEmptying] = useState<TrashItem[] | null>(null);
  const now = useNow();
  const sources = trashSources();

  // Fresh every time the view opens, and again after a profile switch emptied the store.
  const opened = useRef(false);
  useEffect(() => {
    if (opened.current && status !== 'idle') return;
    opened.current = true;
    void load();
  }, [status, load]);

  const q = search.trim();
  const shown = useMemo(() => visibleItems(items, kind, q), [items, kind, q]);
  const count = (k: TrashKind) => (k === 'all' ? items.length : items.filter((i) => i.source === k).length);
  const iconOf = (source: string): IconName => sources.find((s) => s.id === source)?.icon ?? 'trash';
  const labelOf = (source: string) => sources.find((s) => s.id === source)?.label ?? source;

  let body;
  if (status === 'idle' || status === 'loading') body = <LoadingState title={S.trashView.loadingTitle} className="pt-24" />;
  else if (status === 'error') body = <ErrorState title={S.trashView.errorTitle} error={error} onRetry={() => void load()} className="pt-24" />;
  else if (items.length === 0)
    body = <StateMessage picture="trash" title={S.trashView.nothingTitle} detail={S.trashView.nothingDetail} className="pt-24" />;
  else if (shown.length === 0)
    body = (
      <StateMessage
        picture="search"
        title={S.trashView.noMatchesTitle}
        detail={S.trashView.noMatchesDetail(q)}
        action={q ? <Button onClick={() => setSearch('')}>{S.trashView.clearSearch}</Button> : undefined}
        className="pt-16"
      />
    );
  else
    body = (
      <ul aria-label={S.trashView.list} className="flex flex-col gap-3">
        {shown.map((item) => (
          <TrashRow key={itemKey(item)} item={item} icon={iconOf(item.source)} now={now} busy={busy.includes(itemKey(item))} onPurge={setPurging} />
        ))}
      </ul>
    );

  return (
    <div className="flex h-full flex-col">
      <header className="flex min-h-16 flex-wrap items-center gap-x-5 gap-y-3 px-4 pb-3 pt-4">
        <h1 className="wd-text-module-title text-ink">{S.trashView.title}</h1>
        <div role="group" aria-label={S.trashView.kinds} className="flex items-center gap-1">
          <KindChip label={S.trashView.all} count={count('all')} active={kind === 'all'} onClick={() => setKind('all')} />
          {sources.map((s) => (
            <KindChip key={s.id} label={s.label} count={count(s.id)} active={kind === s.id} onClick={() => setKind(s.id)} />
          ))}
        </div>
        <div role="search" className="flex min-w-0 flex-1 items-center">
          <div className="relative min-w-32 max-w-72 flex-1">
            <Icon name="search" className="pointer-events-none absolute left-0 top-2 size-4 text-ink-muted" />
            <input
              type="search"
              aria-label={S.trashView.search}
              placeholder={S.trashView.searchPlaceholder}
              className="field pl-6"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape' && search) {
                  e.stopPropagation();
                  setSearch('');
                }
              }}
            />
          </div>
        </div>
        <Button variant="danger" className="ml-auto" disabled={status !== 'ready' || shown.length === 0} onClick={() => setEmptying(shown)}>
          <Icon name="trash" className="size-4" />
          {S.trashView.empty}
        </Button>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto px-4 pb-8">
        <div className="mx-auto flex max-w-prose flex-col gap-3">
          {status === 'ready' &&
            failed.map((f) => (
              <p key={f.source} role="alert" className="wd-text-caption text-danger">
                {S.trashView.partlyFailed(labelOf(f.source), f.error)}
              </p>
            ))}
          {body}
        </div>
      </div>
      {purging && (
        <Dialog
          title={S.trashView.purgeTitle(purging.title)}
          onClose={() => setPurging(null)}
          footer={
            <>
              <Button onClick={() => setPurging(null)}>{S.common.cancel}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  void purge(purging);
                  setPurging(null);
                }}
              >
                {S.trashView.purge}
              </Button>
            </>
          }
        >
          <p className="wd-text-body text-ink">{S.trashView.purgeDetail}</p>
          {purging.shared && <p className="wd-text-body mt-2 text-danger">{S.trashView.purgeShared(purging.origin)}</p>}
        </Dialog>
      )}
      {emptying && (
        <Dialog
          title={S.trashView.emptyTitle(emptying.length)}
          onClose={() => setEmptying(null)}
          footer={
            <>
              <Button onClick={() => setEmptying(null)}>{S.common.cancel}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  void empty(emptying);
                  setEmptying(null);
                }}
              >
                {S.trashView.emptyConfirm(emptying.length)}
              </Button>
            </>
          }
        >
          <p className="wd-text-body text-ink">{S.trashView.emptyDetail(emptying.length)}</p>
          {emptying.length < items.length && <p className="wd-text-body mt-2 text-ink-muted">{S.trashView.emptyFiltered}</p>}
          {emptying.some((i) => i.shared) && <p className="wd-text-body mt-2 text-danger">{S.trashView.emptyShared}</p>}
        </Dialog>
      )}
    </div>
  );
}
