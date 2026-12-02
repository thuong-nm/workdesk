import { useEffect } from 'react';
import { api } from '@/lib/api';
import { MODULES, findModule } from '@/modules';
import { useApp } from '@/stores/app';
import { Sidebar } from '@/components/layout/Sidebar';
import { Toaster } from '@/components/ui/Toaster';
import { UpdateBanner } from '@/components/update/UpdateBanner';
import { UpdateScheduler } from '@/components/update/UpdateScheduler';
import { SettingsView } from '@/settings/SettingsView';
import { ErrorBoundary } from '@/components/states/ErrorBoundary';

/** App shell: sidebar of registered modules + the selected module (or Settings). */
export function App() {
  const view = useApp((s) => s.view);

  useEffect(() => {
    void useApp.getState().loadSettings();
  }, []);

  // Another process (the MCP server) wrote to the database: every module reloads what it shows.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    api
      .onDataChanged(() => MODULES.forEach((m) => m.onDataChanged?.()))
      .then((off) => (cancelled ? off() : (unlisten = off)))
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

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
