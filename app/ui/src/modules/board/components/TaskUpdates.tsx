import { useEffect, useLayoutEffect, useMemo, useRef, useState, type FocusEvent, type KeyboardEvent, type TextareaHTMLAttributes } from 'react';
import type { TaskUpdate } from '@/lib/api';
import { formatMoment, fromLocalInput, toLocalInput } from '@/lib/dates';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { useBoard } from '../store';
import { Author } from './Author';

/** "Ctrl" or "Cmd" in hints. */
const MOD = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform) ? 'Cmd' : 'Ctrl';
const isSubmit = (e: KeyboardEvent) => e.key === 'Enter' && (e.ctrlKey || e.metaKey);

/** Unsent composer text per task, so closing the panel or switching tasks doesn't throw it away. */
const drafts = new Map<string, string>();

type UpdateTextProps = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, 'onChange' | 'value'> & {
  value: string;
  onChange: (value: string) => void;
  /** Focus it on mount with the caret at the end (editing an entry). */
  focusOnMount?: boolean;
};

/** Multi-line field with the editor's look (full sketch border), growing with its text. */
function UpdateText({ value, onChange, focusOnMount, ...rest }: UpdateTextProps) {
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight + 4}px`;
  }, [value]);
  useEffect(() => {
    const el = ref.current;
    if (!focusOnMount || !el) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, on mount
  }, []);
  return (
    <textarea
      ref={ref}
      rows={2}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      className="wd-text-body block min-h-16 w-full resize-none rounded-sketch-2 border border-field-line bg-surface px-3 py-2 text-ink focus:shadow-sketch"
      spellCheck
      {...rest}
    />
  );
}

/**
 * The task's Updates: a composer (when + what happened, "Add update" or Ctrl/Cmd+Enter), then the timeline, newest
 * first. An entry is edited in place (click it) and deleted at once with Undo in the toast. The column changes the app
 * records on the same timeline are shown apart, by `TaskHistory` (D94).
 */
export function TaskUpdates({ taskId }: { taskId: string }) {
  const mine = useBoard((s) => s.updatesFor === taskId);
  const all = useBoard((s) => s.updates);
  const updates = useMemo(() => all.filter((u) => u.kind !== 'move'), [all]);
  const status = useBoard((s) => s.updatesStatus);
  const error = useBoard((s) => s.updatesError);
  const loadUpdates = useBoard((s) => s.loadUpdates);

  useEffect(() => {
    void loadUpdates(taskId);
  }, [taskId, loadUpdates]);

  let list;
  if (!mine || status === 'loading' || status === 'idle') {
    list = (
      <p role="status" className="wd-text-body text-ink-muted">
        {S.updates.loading}
      </p>
    );
  } else if (status === 'error') {
    list = (
      <div role="alert" className="flex flex-wrap items-center gap-2">
        <p className="wd-text-body text-danger">
          {S.updates.loadFailed}
          {error ? `: ${error}` : ''}
        </p>
        <Button size="sm" onClick={() => void loadUpdates(taskId)}>
          {S.common.retry}
        </Button>
      </div>
    );
  } else if (updates.length === 0) {
    list = <p className="wd-text-body text-ink-muted">{S.updates.empty}</p>;
  } else {
    list = (
      <ol aria-label={S.updates.title} className="relative flex flex-col gap-4 pl-6">
        {/* The timeline's pencil rule, through the dots. */}
        <span aria-hidden className="absolute bottom-2 left-1h top-2 border-l-thin border-ink-muted" />
        {updates.map((u) => (
          <UpdateEntry key={u.id} update={u} />
        ))}
      </ol>
    );
  }

  return (
    <section aria-labelledby="task-updates-label" className="flex flex-col gap-4">
      <h3 id="task-updates-label" className="field-label">
        {S.updates.title}
      </h3>
      <Composer taskId={taskId} />
      {list}
    </section>
  );
}

function Composer({ taskId }: { taskId: string }) {
  const addUpdate = useBoard((s) => s.addUpdate);
  const [text, setTextState] = useState(() => drafts.get(taskId) ?? '');
  /** null = "now" (the field shows the current time and the update gets the moment it is added). */
  const [when, setWhen] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [busy, setBusy] = useState(false);

  const setText = (v: string) => {
    setTextState(v);
    if (v.trim()) drafts.set(taskId, v);
    else drafts.delete(taskId);
  };

  // While it says "now", keep it current.
  useEffect(() => {
    if (when !== null) return;
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, [when]);

  const submit = async () => {
    const v = text.trim();
    if (!v || busy) return;
    setBusy(true);
    const at = when === null ? undefined : (fromLocalInput(when) ?? undefined);
    const ok = await addUpdate(taskId, v, at);
    setBusy(false);
    if (ok) {
      setText('');
      setWhen(null);
      setNow(Date.now());
    }
  };
  const onKey = (e: KeyboardEvent) => {
    if (isSubmit(e)) {
      e.preventDefault();
      void submit();
    }
  };

  return (
    <div className="flex flex-col gap-2">
      <UpdateText
        aria-label={S.updates.text}
        placeholder={S.updates.placeholder(MOD)}
        value={text}
        onChange={setText}
        onKeyDown={onKey}
      />
      <div className="flex flex-wrap items-end justify-between gap-3">
        <label className="flex items-center gap-2">
          <span className="wd-text-pencil-note text-ink-muted">{S.updates.when}</span>
          <input
            type="datetime-local"
            className="field w-48"
            value={when ?? toLocalInput(now)}
            onChange={(e) => setWhen(e.target.value)}
            onKeyDown={onKey}
          />
        </label>
        <Button size="sm" disabled={!text.trim() || busy} onClick={() => void submit()}>
          {S.updates.add}
        </Button>
      </div>
    </div>
  );
}

function UpdateEntry({ update }: { update: TaskUpdate }) {
  const deleteUpdate = useBoard((s) => s.deleteUpdate);
  const [editing, setEditing] = useState(false);
  const view = useRef<HTMLDivElement>(null);
  const done = (refocus: boolean) => {
    setEditing(false);
    if (refocus) requestAnimationFrame(() => view.current?.focus());
  };

  return (
    <li className="relative">
      <span aria-hidden className="absolute -left-6 top-1 size-3 rounded-blob border-thin border-ink bg-surface" />
      {editing ? (
        <UpdateEditor update={update} onDone={done} />
      ) : (
        <div className="flex items-start gap-1">
          <div
            ref={view}
            role="button"
            tabIndex={0}
            title={S.updates.edit}
            onClick={() => setEditing(true)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && e.target === e.currentTarget) {
                e.preventDefault();
                setEditing(true);
              }
            }}
            className="-ml-2 min-w-0 flex-1 cursor-text rounded-sketch-1 px-2 py-1 hover:bg-surface-sunken"
          >
            <p className="wd-text-pencil-note text-ink-muted">
              <time dateTime={new Date(update.at).toISOString()}>{formatMoment(update.at)}</time>
              {update.author && (
                <>
                  {' · '}
                  <Author name={update.author} person={update.authorPerson} />
                </>
              )}
            </p>
            <p className="wd-text-body whitespace-pre-wrap break-words text-ink">{update.text}</p>
          </div>
          <Button variant="quiet" aria-label={S.updates.delete} title={S.updates.delete} onClick={() => void deleteUpdate(update.id)}>
            <Icon name="trash" className="size-4" />
          </Button>
        </div>
      )}
    </li>
  );
}

/** In-place edit: when + text. Enter (or leaving both fields) saves, Shift+Enter is a new line, Escape cancels. */
function UpdateEditor({ update, onDone }: { update: TaskUpdate; onDone: (refocus: boolean) => void }) {
  const editUpdate = useBoard((s) => s.editUpdate);
  const [text, setText] = useState(update.text);
  const [when, setWhen] = useState(() => toLocalInput(update.at));
  const box = useRef<HTMLDivElement>(null);
  /** Set once the edit is finished (saved or cancelled): a late blur must not save again. */
  const finished = useRef(false);
  const saving = useRef(false);

  const save = async (refocus: boolean) => {
    if (finished.current || saving.current) return;
    const changes: { at?: number; text?: string } = {};
    const v = text.trim();
    if (v !== update.text) changes.text = v;
    // The field shows minutes: only a changed minute changes the moment (an unchanged one keeps its seconds).
    const at = fromLocalInput(when);
    if (at !== null && when !== toLocalInput(update.at)) changes.at = at;
    if (changes.text === undefined && changes.at === undefined) {
      finished.current = true;
      return onDone(refocus);
    }
    saving.current = true;
    const ok = await editUpdate(update.id, changes);
    saving.current = false;
    if (ok) {
      finished.current = true;
      onDone(refocus);
    }
  };
  const cancel = () => {
    finished.current = true;
    onDone(true);
  };
  const onKey = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key === 'Escape') {
      // Cancels the edit; it must not also close the panel around us.
      e.preventDefault();
      e.stopPropagation();
      cancel();
    } else if (e.key === 'Enter' && (!e.shiftKey || e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      void save(true);
    }
  };
  const onBlur = (e: FocusEvent<HTMLDivElement>) => {
    if (!box.current?.contains(e.relatedTarget as Node | null)) void save(false);
  };

  return (
    <div ref={box} onBlur={onBlur} className="flex flex-col gap-2">
      <input
        type="datetime-local"
        aria-label={S.updates.when}
        className="field w-48"
        value={when}
        onChange={(e) => setWhen(e.target.value)}
        onKeyDown={onKey}
      />
      <UpdateText focusOnMount aria-label={S.updates.text} value={text} onChange={setText} onKeyDown={onKey} />
      <p className="wd-text-caption text-ink-muted">{S.updates.editHint}</p>
    </div>
  );
}
