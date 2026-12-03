import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { MODULES } from '@/modules';
import { useApp, type View } from '@/stores/app';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { NotificationBell } from '@/notifications/NotificationBell';

function NavItem({ icon, label, active, onClick }: { icon: IconName; label: string; active: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? 'page' : undefined}
      aria-label={label}
      className="wd-text-label flex w-full items-center gap-3 rounded-sketch-1 px-3 py-2 text-left text-ink hover:bg-surface"
    >
      <span className={cn('shrink-0 rounded-swash p-half', active && 'bg-highlight-yellow wide:bg-transparent')}>
        <Icon name={icon} />
      </span>
      <span className={cn('hidden truncate rounded-swash px-1 wide:inline', active && 'bg-highlight-yellow text-on-highlight')}>{label}</span>
    </button>
  );
}

const isActive = (view: View, id: string) =>
  id === 'settings' || id === 'trash' ? view.kind === id : view.kind === 'module' && view.id === id;

/**
 * Notebook spine: the app name with the notification bell, the registered modules, then Trash and Settings at the
 * bottom. Sync problems that need you show in the bell; the sync state itself is in Settings → Account.
 */
export function Sidebar() {
  const view = useApp((s) => s.view);
  const setView = useApp((s) => s.setView);
  return (
    <nav aria-label={S.app.modules} className="relative flex h-full w-16 shrink-0 flex-col border-r border-ink bg-surface-sunken py-4 pl-4 pr-2 wide:w-sidebar">
      <div aria-hidden className="spine-holes absolute bottom-0 left-1 top-0 w-3" />
      <div className="mb-6 flex items-center gap-2 pl-2 wide:pl-3">
        <p className="wd-text-module-title hidden min-w-0 flex-1 truncate text-ink wide:block">
          <span className="mark-under">{S.app.name}</span>
        </p>
        <NotificationBell />
      </div>
      <ul className="flex flex-1 flex-col gap-1">
        {MODULES.map((m) => (
          <li key={m.id}>
            <NavItem icon={m.icon} label={m.name} active={isActive(view, m.id)} onClick={() => setView({ kind: 'module', id: m.id })} />
          </li>
        ))}
      </ul>
      <NavItem icon="trash" label={S.trashView.title} active={isActive(view, 'trash')} onClick={() => setView({ kind: 'trash' })} />
      <NavItem icon="settings" label={S.app.settings} active={isActive(view, 'settings')} onClick={() => setView({ kind: 'settings' })} />
    </nav>
  );
}
