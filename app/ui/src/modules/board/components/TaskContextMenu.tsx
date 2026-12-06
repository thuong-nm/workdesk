import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import type { Task } from '@/lib/api';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { useAccount } from '@/stores/account';
import { boardName, isDeveloper, useProjects } from '@/stores/projects';
import { StatusDot } from '@/components/ui/Marks';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { columnsOf, homeColumnId, useBoard, type TaskMenu } from '../store';
import { ProjectBadge } from './ProjectBadge';

const MENU = 'sketchy shadow-float fixed z-50 flex w-64 flex-col rounded-sketch-3 bg-surface p-1 text-ink';
const SUBMENU = 'sketchy shadow-float absolute top-0 z-50 flex max-h-72 w-64 flex-col overflow-y-auto rounded-sketch-3 bg-surface p-1 text-ink';
const ITEM =
  'wd-text-body flex w-full items-center gap-2 rounded-sketch-1 px-2 py-1h text-left text-ink hover:bg-surface-sunken focus:bg-surface-sunken disabled:text-ink-muted';
/** Keeps the menu this far from the window's edges (px). */
const MARGIN = 8;

type Sub = 'column' | 'project';

/** The card of a task (where focus goes back to). */
const cardOf = (taskId: string) => document.querySelector<HTMLElement>(`[data-task-id="${taskId.replace(/["\\]/g, '\\$&')}"]`);

/**
 * The right-click menu of a card (also Shift+F10 or the Menu key on a focused card): Open, Move to column ▸, Move to
 * project ▸ (signed in, with another board) and Move to trash. Arrow keys move between entries, → opens a submenu and
 * ← closes it, Escape or a press outside closes the menu.
 */
export function TaskContextMenu() {
  const menu = useBoard((s) => s.menu);
  if (!menu) return null;
  return <Menu key={`${menu.taskId}:${menu.x}:${menu.y}`} menu={menu} />;
}

function Menu({ menu }: { menu: TaskMenu }) {
  const task = useBoard((s) => s.tasks.find((t) => t.id === menu.taskId) ?? null);
  // A developer neither deletes tasks nor moves them to another project. The task's board: its own in My Board.
  const board = useBoard((s) => (s.allBoards ? task?.projectId : s.boardId));
  const developer = useProjects((s) => isDeveloper(s, board ?? undefined));
  const closeMenu = useBoard((s) => s.closeMenu);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: menu.x, top: menu.y });
  const [flip, setFlip] = useState(false);
  const [sub, setSub] = useState<Sub | null>(null);
  const focusSub = useRef(false);

  const close = useCallback(
    (refocus: boolean) => {
      closeMenu();
      if (refocus) cardOf(menu.taskId)?.focus();
    },
    [closeMenu, menu.taskId],
  );

  // Drawn where it was asked for, moved back inside the window; submenus open to the left near the right edge.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const left = Math.max(MARGIN, Math.min(menu.x, window.innerWidth - r.width - MARGIN));
    const top = Math.max(MARGIN, Math.min(menu.y, window.innerHeight - r.height - MARGIN));
    setPos({ left, top });
    setFlip(left + 2 * r.width + MARGIN > window.innerWidth);
    el.querySelector<HTMLElement>('[data-menu-level="0"]')?.focus();
  }, [menu.x, menu.y]);

  // A press outside, a scroll, a resize or leaving the window closes it.
  useEffect(() => {
    const onDown = (e: Event) => {
      if (ref.current && !ref.current.contains(e.target as Node)) close(false);
    };
    const onAway = () => close(false);
    document.addEventListener('mousedown', onDown, true);
    document.addEventListener('contextmenu', onDown, true);
    window.addEventListener('resize', onAway);
    window.addEventListener('blur', onAway);
    document.addEventListener('scroll', onAway, true);
    return () => {
      document.removeEventListener('mousedown', onDown, true);
      document.removeEventListener('contextmenu', onDown, true);
      window.removeEventListener('resize', onAway);
      window.removeEventListener('blur', onAway);
      document.removeEventListener('scroll', onAway, true);
    };
  }, [close]);

  // The task went away meanwhile (deleted, moved, filtered out).
  useEffect(() => {
    if (!task) close(false);
  }, [task, close]);

  // A submenu opened from the keyboard: its first entry takes the focus.
  useEffect(() => {
    if (!sub || !focusSub.current) return;
    focusSub.current = false;
    ref.current?.querySelector<HTMLElement>('[data-menu-level="1"]:not(:disabled)')?.focus();
  }, [sub]);

  if (!task) return null;

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    const level = target.dataset.menuLevel ?? '0';
    const entries = Array.from(ref.current?.querySelectorAll<HTMLElement>(`[data-menu-level="${level}"]`) ?? []).filter(
      (el) => !(el as HTMLButtonElement).disabled,
    );
    const at = entries.indexOf(target);
    const go = (i: number) => entries[(i + entries.length) % entries.length]?.focus();
    const trigger = () => ref.current?.querySelector<HTMLElement>(`[data-sub="${sub}"]`);
    switch (e.key) {
      case 'ArrowDown':
        go(at + 1);
        break;
      case 'ArrowUp':
        go(at < 0 ? -1 : at - 1);
        break;
      case 'Home':
        go(0);
        break;
      case 'End':
        go(-1);
        break;
      case 'ArrowRight':
      case 'Enter':
      case ' ': {
        const opens = target.dataset.sub as Sub | undefined;
        if (!opens) return;
        focusSub.current = true;
        setSub(opens);
        break;
      }
      case 'ArrowLeft':
        if (level !== '1') return;
        trigger()?.focus();
        setSub(null);
        break;
      case 'Escape':
        if (level === '1') {
          trigger()?.focus();
          setSub(null);
        } else close(true);
        break;
      case 'Tab':
        close(true);
        break;
      default:
        return;
    }
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <div
      ref={ref}
      role="menu"
      aria-label={S.task.actions(task.title)}
      style={{ left: pos.left, top: pos.top }}
      className={MENU}
      onKeyDown={onKeyDown}
      onContextMenu={(e) => e.preventDefault()}
    >
      <Entry
        icon="pencil"
        onHover={() => setSub(null)}
        onClick={() => {
          close(false);
          useBoard.getState().select(task.id);
        }}
      >
        {S.task.open}
      </Entry>
      <ColumnsEntry task={task} open={sub === 'column'} flip={flip} onOpen={() => setSub('column')} onDone={close} />
      {!developer && (
        <>
          <ProjectsEntry task={task} open={sub === 'project'} flip={flip} onOpen={() => setSub('project')} onClose={() => setSub(null)} onDone={close} />
          <div role="separator" className="my-1 border-t-thin border-dashed border-ink-faint" />
          <Entry
            icon="trash"
            danger
            onHover={() => setSub(null)}
            onClick={() => {
              close(false);
              void useBoard.getState().deleteTask(task.id);
            }}
          >
            {S.task.moveToTrash}
          </Entry>
        </>
      )}
    </div>
  );
}

function Entry({ icon, danger, onClick, onHover, children }: { icon: IconName; danger?: boolean; onClick: () => void; onHover: () => void; children: ReactNode }) {
  return (
    <button type="button" role="menuitem" data-menu-level="0" tabIndex={-1} className={cn(ITEM, danger && 'text-danger')} onMouseEnter={onHover} onClick={onClick}>
      <Icon name={icon} className="size-4 shrink-0" />
      <span className="min-w-0 flex-1 truncate">{children}</span>
    </button>
  );
}

/** A top-level entry that opens a submenu (on hover, click, → or Enter). */
function SubEntry({ sub, icon, label, open, flip, onOpen, children }: {
  sub: Sub;
  icon: IconName;
  label: string;
  open: boolean;
  flip: boolean;
  onOpen: () => void;
  children: ReactNode;
}) {
  return (
    <div className="relative">
      <button
        type="button"
        role="menuitem"
        data-menu-level="0"
        data-sub={sub}
        tabIndex={-1}
        aria-haspopup="menu"
        aria-expanded={open}
        className={cn(ITEM, open && 'bg-surface-sunken')}
        onMouseEnter={onOpen}
        onClick={onOpen}
      >
        <Icon name={icon} className="size-4 shrink-0" />
        <span className="min-w-0 flex-1 truncate">{label}</span>
        <Icon name="chevron" className="size-4 shrink-0 -rotate-90" />
      </button>
      {open && (
        <div role="menu" aria-label={label} className={cn(SUBMENU, flip ? 'right-full mr-1' : 'left-full ml-1')}>
          {children}
        </div>
      )}
    </div>
  );
}

/** Move to column ▸ the columns of the task's own board (on My Board, a project's task: its project's). */
function ColumnsEntry({ task, open, flip, onOpen, onDone }: { task: Task; open: boolean; flip: boolean; onOpen: () => void; onDone: (refocus: boolean) => void }) {
  const columns = useBoard((s) => columnsOf(s, task.projectId));
  const here = useBoard((s) => homeColumnId(s, task));
  return (
    <SubEntry sub="column" icon="board" label={S.task.moveToColumn} open={open} flip={flip} onOpen={onOpen}>
      {columns.map((c) => (
        <button
          key={c.id}
          type="button"
          role="menuitem"
          data-menu-level="1"
          tabIndex={-1}
          disabled={c.id === here}
          className={ITEM}
          onClick={() => {
            onDone(true);
            void useBoard.getState().moveTaskToColumn(task.id, c.id);
          }}
        >
          <StatusDot color={c.color} />
          <span className="min-w-0 flex-1 truncate">{c.name}</span>
          {c.id === here && (
            <>
              <Icon name="check" className="size-4 shrink-0" />
              <span className="sr-only">{S.task.currentColumn}</span>
            </>
          )}
        </button>
      ))}
    </SubEntry>
  );
}

/** Move to project ▸ every other board (projects need a signed-in account and a second board). */
function ProjectsEntry({ task, open, flip, onOpen, onClose, onDone }: {
  task: Task;
  open: boolean;
  flip: boolean;
  onOpen: () => void;
  onClose: () => void;
  onDone: (refocus: boolean) => void;
}) {
  const signedIn = useAccount((s) => s.status?.profile === 'account');
  const projects = useProjects((s) => s.projects);
  const targets = signedIn ? projects.filter((p) => p.id !== task.projectId) : [];
  if (targets.length === 0) return null;
  return (
    <SubEntry sub="project" icon="people" label={S.task.moveToProject} open={open} flip={flip} onOpen={onOpen}>
      {targets.map((p) => (
        <button
          key={p.id}
          type="button"
          role="menuitem"
          data-menu-level="1"
          tabIndex={-1}
          className={ITEM}
          onClick={() => {
            onClose();
            onDone(false);
            void useBoard
              .getState()
              .moveTaskToProject(task, p.id)
              .then((problem) => problem && toast({ title: S.projects.moveFailed, description: problem, variant: 'error' }));
          }}
        >
          {p.personal ? <Icon name="board" className="size-5 shrink-0" /> : <ProjectBadge project={p} />}
          <span className="min-w-0 flex-1 truncate">{boardName(p)}</span>
        </button>
      ))}
    </SubEntry>
  );
}
