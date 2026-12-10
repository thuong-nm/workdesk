import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react';
import { api, errorMessage, PRIORITIES, type Priority, type Task, type TaskPatch } from '@/lib/api';
import { cn } from '@/lib/cn';
import { dateLocale } from '@/lib/i18n';
import { asUrl } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { useAccount } from '@/stores/account';
import { isDeveloper, useProjects } from '@/stores/projects';
import { Button } from '@/components/ui/Button';
import { Select, TextInput } from '@/components/ui/Field';
import { Icon } from '@/components/sketch/Icon';
import { Avatar } from '@/components/ui/Marks';
import { AiMark } from '@/components/ui/AiMark';
import { MarkdownEditor } from '@/components/editor';
import { StateMessage } from '@/components/states/States';
import { columnsOf, homeColumnId, sourcesOf, typesOf, useBoard } from '../store';
import { AssigneesInput } from './AssigneesInput';
import { TaskHistory } from './TaskHistory';
import { TaskUpdates } from './TaskUpdates';
import { DateInput } from './DateInput';
import { PropertyRow, TaskProperties } from './TaskProperties';
import { useDraft } from '../hooks/useDraft';
import { useAvatar } from '../hooks/useAvatars';
import { MoveToProjectDialog } from './MoveToProjectDialog';
import { SourceDetailDialog } from './SourceDetailDialog';
import { useAutosave } from '../hooks/useAutosave';

const fmt = (ms: number) => new Date(ms).toLocaleString(dateLocale());

/** How long the old sheet takes to slide out when another task is picked (index.css → .slide-out-right). */
export const SWITCH_MS = 150;

/**
 * Drawn outside the panel, yet a press in them is not a press outside it: dialogs, popovers and menus (the panel's
 * own or anyone's), listboxes, and floating layers such as toasts (`data-layer`).
 */
const KEEPS_PANEL_OPEN = '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [data-layer]';

const prefersReducedMotion = () =>
  typeof window.matchMedia === 'function' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

/** What a sheet shows: a task, or its loading / gone state. */
interface Sheet {
  id: string;
  task: Task | null;
  gone: boolean;
}

/**
 * Right-side panel: the task's code (click to copy, D119) and title, then every property as a "label | value" row
 * (Status — the task's column, D136 — and the other built-in ones, then the board's custom fields), the description (edited like a note: saved as you type, D124), the
 * source with its detail behind a button (D120) and the updates; who created it and its status history with who moved
 * it (D122);
 * Move to project and Move to trash stay at its foot. Escape or a press outside it closes it (a press on a card opens
 * that card instead); picking another task slides the old sheet out, then the new one in.
 */
export function TaskDetailPanel() {
  const selectedId = useBoard((s) => s.selectedId);
  const selected = useBoard((s) => s.selected);
  const gone = useBoard((s) => s.selectedGone);
  const select = useBoard((s) => s.select);
  const ref = useRef<HTMLElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  /** False when a press outside closed the panel: focus stays where that press put it. */
  const restoreFocus = useRef(true);

  // `shown` follows the selection. When another task is picked while a sheet is open, the old sheet stays as
  // `leaving` for SWITCH_MS while it slides out (the store already holds the new selection), then the new one opens.
  const [shown, setShown] = useState<Sheet | null>(null);
  const [leaving, setLeaving] = useState<Sheet | null>(null);
  if (selectedId !== (shown?.id ?? null) || (shown && (shown.task !== selected || shown.gone !== gone))) {
    if (shown && selectedId && shown.id !== selectedId && !leaving && !prefersReducedMotion()) setLeaving(shown);
    setShown(selectedId ? { id: selectedId, task: selected, gone } : null);
  }
  const sheet = leaving ?? shown;
  const sheetId = sheet?.id ?? null;

  useEffect(() => {
    if (!leaving) return;
    const timer = setTimeout(() => setLeaving(null), SWITCH_MS);
    return () => clearTimeout(timer);
  }, [leaving]);

  /** The field being edited in the panel saves (fields autosave on blur; unmounting doesn't fire blur). */
  const flush = useCallback(() => {
    const el = document.activeElement as HTMLElement | null;
    if (el && el !== ref.current && ref.current?.contains(el)) el.blur();
  }, []);

  const close = useCallback(() => {
    flush();
    select(null);
  }, [flush, select]);

  // Switching: whatever is being typed in the old sheet saves before it goes.
  useLayoutEffect(() => {
    if (leaving) flush();
  }, [leaving, flush]);

  // Focus moves into the sheet when it opens and back to the card when the panel closes (not after a press outside,
  // and not when another task's sheet takes its place).
  useEffect(() => {
    if (!sheetId) return;
    opener.current = document.activeElement as HTMLElement | null;
    restoreFocus.current = true;
    ref.current?.focus({ preventScroll: true });
    return () => {
      if (!restoreFocus.current || useBoard.getState().selectedId) return;
      const card = document.querySelector<HTMLElement>(`[data-task-id="${sheetId.replace(/["\\]/g, '\\$&')}"]`);
      (card ?? opener.current)?.focus?.();
    };
  }, [sheetId]);

  // Escape anywhere on the page closes the panel (dialogs and the editor stop it first).
  useEffect(() => {
    if (!selectedId) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented && !document.querySelector('[aria-modal="true"]')) close();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [selectedId, close]);

  // A press outside closes it: the board, the columns, the header, the sidebar. Not a press on a card (a click opens
  // that card, a drag moves it — either way the field being edited saves first), nor in a dialog, popover, menu or
  // toast. Listening in the capture phase sees the press before anything else can stop it.
  useEffect(() => {
    if (!selectedId) return;
    const onDown = (e: PointerEvent) => {
      if (e.button > 0) return; // right / middle button
      const target = e.target instanceof Element ? e.target : null;
      if (!target || ref.current?.contains(target)) return;
      if (target.closest(KEEPS_PANEL_OPEN) || document.querySelector('[aria-modal="true"]')) return;
      if (target.closest('[data-task-id]')) {
        flush();
        return;
      }
      restoreFocus.current = false;
      close();
    };
    document.addEventListener('pointerdown', onDown, true);
    return () => document.removeEventListener('pointerdown', onDown, true);
  }, [selectedId, close, flush]);

  if (!sheet) return null;
  const isLeaving = sheet === leaving;
  return (
    <aside
      key={sheet.id}
      ref={ref}
      tabIndex={-1}
      aria-label={S.task.details}
      data-leaving={isLeaving || undefined}
      className={cn(
        'sketchy shadow-float absolute bottom-0 right-0 top-0 z-30 flex w-panel max-w-full flex-col rounded-sheet bg-surface text-ink',
        isLeaving ? 'slide-out-right pointer-events-none' : 'slide-in-right',
      )}
    >
      <div className="flex items-center justify-between gap-2 px-5 pb-2 pt-4">
        <h2 className="wd-text-section-title">{S.task.details}</h2>
        <button type="button" className="btn-quiet" aria-label={S.common.close} onClick={close}>
          <Icon name="close" />
        </button>
      </div>
      {sheet.task ? (
        <TaskForm key={sheet.task.id} task={sheet.task} onClose={close} />
      ) : sheet.gone ? (
        <StateMessage picture="search" title={S.task.gone} detail={S.task.goneDetail} action={<Button onClick={close}>{S.common.close}</Button>} />
      ) : (
        <StateMessage picture="spiral" title={S.common.loading} role="status" />
      )}
    </aside>
  );
}

function TaskForm({ task, onClose }: { task: Task; onClose: () => void }) {
  const types = useBoard((s) => typesOf(s, task.projectId));
  // Its own board's columns and the one it really is in (on My Board, a project's task: its project's).
  const columns = useBoard((s) => columnsOf(s, task.projectId));
  const columnId = useBoard((s) => homeColumnId(s, task));
  const columnName = useBoard((s) => s.homes[task.id]?.columnName ?? task.columnName);
  const moveTaskToColumn = useBoard((s) => s.moveTaskToColumn);
  const sources = useBoard((s) => sourcesOf(s, task.projectId));
  const updateTask = useBoard((s) => s.updateTask);
  const deleteTask = useBoard((s) => s.deleteTask);
  // Another board to move it to: projects need an account, and there must be a board besides the task's own.
  const signedIn = useAccount((s) => s.status?.profile === 'account');
  const otherBoards = useProjects((s) => s.projects.some((p) => p.id !== task.projectId));
  // A developer neither deletes tasks nor moves them to another project.
  const board = useBoard((s) => (s.allBoards ? task.projectId : s.boardId));
  const developer = useProjects((s) => isDeveloper(s, board ?? undefined));
  const canMove = signedIn && otherBoards && !developer;
  const [moving, setMoving] = useState(false);
  const [sourceDetail, setSourceDetail] = useState(false);
  const title = useDraft(task.title);
  const source = useDraft(task.source);
  const save = (patch: TaskPatch) => void updateTask(task.id, patch);
  const saveDate = (patch: TaskPatch) => updateTask(task.id, patch);
  const url = asUrl(source.draft);
  const description = useAutosave(task.description, (text) => save({ description: text }));
  const copyCode = () =>
    navigator.clipboard
      .writeText(task.code)
      .then(() => toast({ title: S.task.codeCopied(task.code) }))
      .catch((e) => toast({ title: S.task.copyFailed, description: errorMessage(e), variant: 'error' }));

  const blurOnEnter = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') e.currentTarget.blur();
  };

  return (
    <>
      <div className="task-sheet min-h-0 flex-1 overflow-y-auto px-5 pb-5 pt-1">
        <div className="task-sheet-grid">
          <div className="task-sheet-title">
            {task.code && (
              <button
                type="button"
                className="wd-text-caption btn-quiet -ml-2 min-h-6 px-2 py-0 tabular-nums text-ink-muted"
                title={S.task.copyCode(task.code)}
                aria-label={S.task.copyCode(task.code)}
                onClick={copyCode}
              >
                {task.code}
              </button>
            )}
            <TextInput
              id="task-title"
              aria-label={S.task.title}
              strong
              value={title.draft}
              onFocus={() => title.setFocused(true)}
              onChange={(e) => title.setDraft(e.target.value)}
              onKeyDown={blurOnEnter}
              onBlur={() => {
                title.setFocused(false);
                const v = title.draft.trim();
                if (!v) title.setDraft(task.title);
                else if (v !== task.title) save({ title: v });
              }}
            />
          </div>

          <section aria-label={S.task.details} className="task-sheet-props flex flex-col gap-1">
            <PropertyRow icon="board" label={S.task.status} htmlFor="task-status">
              <Select
                id="task-status"
                value={columnId}
                onChange={(e) => {
                  if (e.target.value !== columnId) void moveTaskToColumn(task.id, e.target.value);
                }}
              >
                {/* Its board's columns are not loaded yet: the one it is in still shows. */}
                {!columns.some((c) => c.id === columnId) && <option value={columnId}>{columnName}</option>}
                {columns.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
              </Select>
            </PropertyRow>
            <PropertyRow icon="select" label={S.task.type} htmlFor="task-type">
              <Select
                id="task-type"
                value={task.typeId ?? ''}
                onChange={(e) => {
                  if (e.target.value !== (task.typeId ?? '')) save({ taskType: e.target.value });
                }}
              >
                <option value="">{S.task.noType}</option>
                {types.map((t) => (
                  <option key={t.id} value={t.id}>
                    {t.name}
                  </option>
                ))}
              </Select>
            </PropertyRow>
            <PropertyRow icon="flag" label={S.task.priority} htmlFor="task-priority">
              <Select
                id="task-priority"
                value={task.priority ?? ''}
                onChange={(e) => {
                  const v = e.target.value as Priority | '';
                  if (v !== (task.priority ?? '')) save({ priority: v });
                }}
              >
                <option value="">{S.task.noPriority}</option>
                {PRIORITIES.map((p) => (
                  <option key={p} value={p}>
                    {S.task.priorities[p]}
                  </option>
                ))}
              </Select>
            </PropertyRow>
            <PropertyRow icon="calendar" label={S.task.startDate} htmlFor="task-start">
              <DateInput id="task-start" value={task.startDate} max={task.dueDate ?? undefined} onSave={(startDate) => saveDate({ startDate })} />
            </PropertyRow>
            <PropertyRow icon="calendar" label={S.task.dueDate} htmlFor="task-due">
              <DateInput id="task-due" value={task.dueDate} min={task.startDate ?? undefined} onSave={(dueDate) => saveDate({ dueDate })} />
            </PropertyRow>
            <PropertyRow icon="people" label={S.task.assignees} htmlFor="task-assignees">
              <AssigneesInput projectId={task.projectId} value={task.assignees} onChange={(names) => save({ assignees: names })} />
            </PropertyRow>
            <TaskProperties task={task} />
          </section>

          <div className="task-sheet-main flex flex-col gap-4">
            <div>
              <p className="field-label" id="task-description-label">
                {S.task.description}
              </p>
              <MarkdownEditor
                id="task-description"
                variant="page"
                label={S.task.description}
                value={task.description}
                placeholder={S.task.descriptionEmpty}
                hint={S.task.descriptionHint}
                onChange={description.change}
                onSave={description.saveNow}
                onBlur={description.flush}
                className="-mx-4"
              />
            </div>

            {/* The source and its detail belong together, under the description (D120). */}
            <div>
              <label className="field-label" htmlFor="task-source">
                {S.task.source}
              </label>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
                <div className="flex min-w-48 flex-1 items-center gap-2">
                  <TextInput
                    id="task-source"
                    list="task-source-suggestions"
                    value={source.draft}
                    placeholder={S.task.sourcePlaceholder}
                    onFocus={() => source.setFocused(true)}
                    onChange={(e) => source.setDraft(e.target.value)}
                    onKeyDown={blurOnEnter}
                    onBlur={() => {
                      source.setFocused(false);
                      const v = source.draft.trim();
                      if (v !== task.source) save({ source: v });
                    }}
                  />
                  {url && (
                    <Button
                      variant="quiet"
                      aria-label={S.task.openSource}
                      title={url.href}
                      onClick={() => api.openUrl(url.href).catch((e) => toast({ title: S.task.openSource, description: errorMessage(e), variant: 'error' }))}
                    >
                      <Icon name="external" />
                    </Button>
                  )}
                </div>
                <Button onClick={() => setSourceDetail(true)}>
                  <Icon name="link" className="size-4" />
                  {task.sourceDetail ? S.task.showSourceDetail : S.task.addSourceDetail}
                </Button>
              </div>
              <datalist id="task-source-suggestions">
                {sources.map((s) => (
                  <option key={s} value={s} />
                ))}
              </datalist>
            </div>

            <TaskUpdates taskId={task.id} />
          </div>

          <div className="task-sheet-meta flex flex-col gap-4">
            <div className="wd-text-caption flex flex-col gap-half text-ink-muted">
              <p className="flex flex-wrap items-center gap-x-1">
                <span>
                  {S.task.created} {fmt(task.createdAt)}
                </span>
                {task.createdBy && <CreatedBy task={task} />}
              </p>
              <p>
                {S.task.updated} {fmt(task.updatedAt)}
              </p>
            </div>

            <TaskHistory taskId={task.id} />
          </div>
        </div>
      </div>

      {/* Always in sight, whatever the panel is scrolled to. */}
      <div className="flex shrink-0 flex-wrap items-center justify-end gap-3 border-t-thin border-dashed border-ink-faint px-5 py-3">
        {canMove && <Button onClick={() => setMoving(true)}>{S.projects.moveToProject}</Button>}
        {!developer && (
          <Button
            variant="danger"
            onClick={() => {
              void deleteTask(task.id);
              onClose();
            }}
          >
            <Icon name="trash" className="size-4" />
            {S.task.delete}
          </Button>
        )}
      </div>
      {moving && <MoveToProjectDialog task={task} onClose={() => setMoving(false)} />}
      {sourceDetail && <SourceDetailDialog task={task} onClose={() => setSourceDetail(false)} />}
    </>
  );
}

/** "by Ada" with Ada's picture, when the task's creator is known (D122), or with the AI app's mark (D129). */
function CreatedBy({ task }: { task: Task }) {
  const avatar = useAvatar(task.projectId, task.createdByPerson);
  return (
    <span className="inline-flex items-center gap-1">
      {S.task.createdBy(task.createdBy)}
      {avatar && <Avatar person={{ name: task.createdBy, avatar }} className="size-4" />}
      <AiMark name={task.createdBy} person={task.createdByPerson} />
    </span>
  );
}
