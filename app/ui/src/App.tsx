import { useEffect } from 'react';
import { api, type NotificationOpen } from '@/lib/api';
import { MODULES, findModule } from '@/modules';
import { useApp } from '@/stores/app';
import { useAccount } from '@/stores/account';
import { useProjects } from '@/stores/projects';
import { useToasts } from '@/stores/toasts';
import { Sidebar } from '@/components/layout/Sidebar';
import { Toaster } from '@/components/ui/Toaster';
import { UpdateBanner } from '@/components/update/UpdateBanner';
import { UpdateScheduler } from '@/components/update/UpdateScheduler';
import { SettingsView } from '@/settings/SettingsView';
import { TrashView } from '@/trash/TrashView';
import { useTrash } from '@/trash/store';
import { notificationsForProfile, startNotifications, useNotifications } from '@/notifications/store';
import { ErrorBoundary } from '@/components/states/ErrorBoundary';

/** Subscribes to a Tauri event through `api`; the returned cleanup also works before `listen` has resolved. */
function subscribe(listen: Promise<() => void>): () => void {
  let unlisten: (() => void) | undefined;
  let cancelled = false;
  listen.then((off) => (cancelled ? off() : (unlisten = off))).catch(() => {});
  return () => {
    cancelled = true;
    unlisten?.();
  };
}

/** The app switched database (sign-in / sign-out): nothing from the previous one may stay on screen. */
function onProfileChanged() {
  MODULES.forEach((m) => m.onProfileChanged?.());
  // Toast actions ("Undo") point at rows of the previous database.
  useToasts.setState((s) => ({ toasts: s.toasts.filter((t) => !t.action) }));
  void useApp.getState().reloadForProfile();
  void useAccount.getState().load();
  void useProjects.getState().resetForProfile();
  useTrash.getState().reset();
  notificationsForProfile();
}

/**
 * Another process wrote to the database: every module reloads, and so do the trash and the bell's general
 * notifications (the sync stores new ones) and due tasks.
 */
function onDataChanged() {
  MODULES.forEach((m) => m.onDataChanged?.());
  void useTrash.getState().reload();
  void useNotifications.getState().loadGeneral();
  void useNotifications.getState().loadDue();
}

/** A `workdesk://project/<id>` link (the invitation email's button) waiting in Rust: open its project. */
async function takeLink() {
  try {
    const id = await api.appTakeOpenRequest();
    if (id) await useProjects.getState().openFromLink(id);
  } catch {
    // No link to take (the browser preview, or Rust failed): nothing to open.
  }
}

/** A system notification was clicked (Rust has brought the window to the front): open its task, or the bell on its tab. */
function onNotificationOpen({ tab, projectId, taskId }: NotificationOpen) {
  const n = useNotifications.getState();
  if (projectId && taskId) void n.openTask(projectId, taskId);
  // Already open: switch tabs, so what the other tabs showed still counts as read when it closes.
  else if (n.open) n.setTab(tab);
  else n.openPanel(tab);
}

/** App shell: sidebar of registered modules + the selected module (or Trash, or Settings). */
export function App() {
  const view = useApp((s) => s.view);

  useEffect(() => {
    void useApp.getState().loadSettings();
    void useAccount.getState().load();
    void useProjects.getState().load();
  }, []);
  useEffect(() => startNotifications(), []);

  // Another process (the MCP server, or a sync that pulled changes) wrote to the database: every module reloads.
  useEffect(() => subscribe(api.onDataChanged(onDataChanged)), []);
  useEffect(() => subscribe(api.onProfileChanged(onProfileChanged)), []);
  useEffect(() => subscribe(api.onSyncStatus((s) => useAccount.getState().setSync(s))), []);
  // A sync or the MCP server changed the projects or the invitations (the board follows the current project).
  useEffect(() => subscribe(api.onProjectsChanged((state) => useProjects.getState().apply(state))), []);
  useEffect(() => subscribe(api.onNotificationOpen(onNotificationOpen)), []);
  // A link: listen first, then take the one the app may have been started with (taking it twice gets null).
  useEffect(() => {
    const off = subscribe(api.onOpenProject(() => void takeLink()));
    void takeLink();
    return off;
  }, []);

  const View = view.kind === 'module' ? (findModule(view.id) ?? MODULES[0]).Component : view.kind === 'trash' ? TrashView : SettingsView;

  return (
    <div className="flex h-full bg-canvas text-ink">
      <Sidebar />
      <main className="relative min-w-0 flex-1 overflow-hidden">
        <ErrorBoundary resetKey={view.kind === 'module' ? view.id : view.kind}>
          <View />
        </ErrorBoundary>
      </main>
      <Toaster />
      <UpdateBanner />
      <UpdateScheduler />
    </div>
  );
}
