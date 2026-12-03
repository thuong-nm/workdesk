import { useState, type KeyboardEvent, type ReactNode } from 'react';
import type { Project } from '@/lib/api';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { useAccount } from '@/stores/account';
import { useApp } from '@/stores/app';
import { boardName, currentProject, useProjects } from '@/stores/projects';
import { Popover } from '@/components/ui/Popover';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { NewProjectDialog } from './NewProjectDialog';
import { ProjectBadge } from './ProjectBadge';
import { ShareDialog } from './ShareDialog';

/** Up / Down move between the menu's entries (Tab works as well: the popover keeps focus inside). */
function arrowKeys(e: KeyboardEvent<HTMLElement>) {
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  const items = Array.from(e.currentTarget.querySelectorAll<HTMLElement>('[data-menu-item]:not(:disabled)'));
  if (items.length === 0) return;
  e.preventDefault();
  const i = items.indexOf(document.activeElement as HTMLElement);
  const step = e.key === 'ArrowDown' ? 1 : -1;
  const next = i < 0 ? (step > 0 ? 0 : items.length - 1) : (i + step + items.length) % items.length;
  items[next].focus();
}

const ITEM = 'flex w-full items-center gap-2 rounded-sketch-1 px-2 py-1h text-left text-ink hover:bg-surface-sunken';
const SECTION = 'mt-2 border-t-thin border-dashed border-ink-faint pt-2';

/**
 * The board header's title: the current board's name (a project's with its icon) and a chevron. It opens the boards
 * menu: your own board, the projects, "New project…" and "Settings…". Invitations are in the notification bell
 * (src/notifications).
 */
export function BoardSwitcher() {
  const [menu, setMenu] = useState(false);
  const [dialog, setDialog] = useState<'create' | 'share' | null>(null);
  const current = useProjects(currentProject);
  const name = current ? boardName(current) : S.board.title;
  const open = (d: 'create' | 'share') => {
    setMenu(false);
    setDialog(d);
  };

  return (
    <div className="relative min-w-0">
      <h1 className="wd-text-module-title text-ink">
        <button
          type="button"
          aria-haspopup="dialog"
          aria-expanded={menu}
          title={S.projects.switchHint}
          // A press here while the menu is open would close it (outside press), then the click would open it again.
          onMouseDown={(e) => menu && e.stopPropagation()}
          onClick={() => setMenu((v) => !v)}
          className="-mx-1 flex max-w-72 items-center gap-1 rounded-sketch-1 px-1 hover:bg-surface-sunken"
        >
          {current && !current.personal && <ProjectBadge project={current} size="md" />}
          <span className="truncate">{name}</span>
          <Icon name="chevron" className="size-5" />
        </button>
      </h1>
      {menu && <BoardMenu onClose={() => setMenu(false)} onCreate={() => open('create')} onShare={() => open('share')} />}
      {dialog === 'create' && <NewProjectDialog onClose={() => setDialog(null)} />}
      {dialog === 'share' && current && !current.personal && <ShareDialog projectId={current.id} onClose={() => setDialog(null)} />}
    </div>
  );
}

function BoardMenu({ onClose, onCreate, onShare }: { onClose: () => void; onCreate: () => void; onShare: () => void }) {
  const projects = useProjects((s) => s.projects);
  const error = useProjects((s) => (s.status === 'error' ? s.error : null));
  const switchTo = useProjects((s) => s.switchTo);
  const profile = useAccount((s) => s.status?.profile ?? null);
  const setView = useApp((s) => s.setView);
  const current = projects.find((p) => p.current);

  return (
    <Popover label={S.projects.menu} onClose={onClose} className="left-0 top-12 w-72 p-2">
      <div onKeyDown={arrowKeys}>
        <ul aria-label={S.projects.menu} className="flex flex-col gap-half">
          {projects.map((p) => (
            <li key={p.id}>
              <BoardItem
                project={p}
                onPick={() => {
                  onClose();
                  void switchTo(p.id);
                }}
              />
            </li>
          ))}
        </ul>
        {error && <p className="wd-text-caption px-2 py-1 text-danger">{error}</p>}

        {profile === 'local' && (
          <div className={SECTION}>
            <p className="wd-text-caption px-2 text-ink-muted">{S.projects.localNote}</p>
            <MenuAction
              icon="cloud"
              onClick={() => {
                onClose();
                setView({ kind: 'settings', section: 'account' });
              }}
            >
              {S.projects.signIn}
            </MenuAction>
          </div>
        )}

        {profile === 'account' && (
          <div className={SECTION}>
            <MenuAction icon="plus" onClick={onCreate}>
              {S.projects.newProject}
            </MenuAction>
            {current && !current.personal && (
              <MenuAction icon="people" onClick={onShare}>
                {S.projects.share}
              </MenuAction>
            )}
          </div>
        )}
      </div>
    </Popover>
  );
}

/** A board of the menu: its name (the current one on a swash); a project also shows its member count. */
function BoardItem({ project: p, onPick }: { project: Project; onPick: () => void }) {
  const members = p.members.length;
  return (
    <button type="button" data-menu-item data-autofocus={p.current || undefined} aria-current={p.current || undefined} onClick={onPick} className={ITEM}>
      {!p.personal && <ProjectBadge project={p} />}
      <span className="min-w-0 flex-1">
        <span className={cn('wd-text-body-strong block truncate', p.current && 'w-fit max-w-full rounded-swash bg-highlight-yellow px-1 text-on-highlight')}>
          {boardName(p)}
        </span>
        {!p.personal && !p.registered && <span className="wd-text-pencil-note block text-ink-muted">{S.projects.notSynced}</span>}
      </span>
      {!p.personal && (
        <span className="flex shrink-0 items-center gap-1 text-ink-muted" title={S.projects.memberCount(members)}>
          <Icon name="people" className="size-4" />
          <span className="wd-text-pencil-note" aria-hidden>
            {members}
          </span>
          <span className="sr-only">{S.projects.memberCount(members)}</span>
        </span>
      )}
    </button>
  );
}

function MenuAction({ icon, onClick, children }: { icon: IconName; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" data-menu-item onClick={onClick} className={cn(ITEM, 'wd-text-label')}>
      <Icon name={icon} className="size-4" />
      {children}
    </button>
  );
}
