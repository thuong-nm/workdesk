import { useEffect } from 'react';
import { api } from '@/lib/api';
import { MODULES, findModule } from '@/modules';
import { useApp } from '@/stores/app';
import { useAccount } from '@/stores/account';
import { useToasts } from '@/stores/toasts';
import { Sidebar } from '@/components/layout/Sidebar';
import { Toaster } from '@/components/ui/Toaster';
import { UpdateBanner } from '@/components/update/UpdateBanner';
import { UpdateScheduler } from '@/components/update/UpdateScheduler';
import { SettingsView } from '@/settings/SettingsView';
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
}

/** App shell: sidebar of registered modules + the selected module (or Settings). */
export function App() {
  const view = useApp((s) => s.view);

  useEffect(() => {
    void useApp.getState().loadSettings();
    void useAccount.getState().load();
  }, []);

  // Another process (the MCP server, or a sync that pulled changes) wrote to the database: every module reloads.
  useEffect(() => subscribe(api.onDataChanged(() => MODULES.forEach((m) => m.onDataChanged?.()))), []);
  useEffect(() => subscribe(api.onProfileChanged(onProfileChanged)), []);
  useEffect(() => subscribe(api.onSyncStatus((s) => useAccount.getState().setSync(s))), []);

  const Module = view.kind === 'module' ? (findModule(view.id) ?? MODULES[0]).Component : null;

  return (
    <div className="flex h-full bg-canvas text-ink">
      <Sidebar />
      <main className="relative min-w-0 flex-1 overflow-hidden">
        <ErrorBoundary resetKey={view.kind === 'module' ? view.id : view.kind}>{Module ? <Module /> : <SettingsView />}</ErrorBoundary>
      </main>
      <Toaster />
      <UpdateBanner />
      <UpdateScheduler />
    </div>
  );
}
