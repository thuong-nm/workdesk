import { useEffect, type ComponentType } from 'react';
import { S } from '@/lib/strings';
import { useApp } from '@/stores/app';
import { useUpdater } from '@/stores/updater';
import { MODULES } from '@/modules';
import { RoughUnderline } from '@/components/sketch/rough';
import { AboutSection } from './AboutSection';
import { AccountSection } from './AccountSection';
import { McpSection } from './McpSection';

interface Section {
  id: string;
  title: string;
  Component: ComponentType;
}

/** Settings: Account, sections contributed by modules (Board → Types), then MCP and About. */
export function SettingsView() {
  const info = useApp((s) => s.info);
  const loadInfo = useApp((s) => s.loadInfo);
  const view = useApp((s) => s.view);
  useEffect(() => {
    if (!info) void loadInfo();
    if (!useUpdater.getState().support) void useUpdater.getState().loadSupport();
  }, [info, loadInfo]);

  // Opened for one section (sidebar sync indicator → Account): bring its heading into view and focus.
  const section = view.kind === 'settings' ? view.section : undefined;
  useEffect(() => {
    if (!section) return;
    const heading = document.getElementById(`settings-${section}`);
    heading?.scrollIntoView?.({ block: 'start' });
    heading?.focus({ preventScroll: true });
  }, [view, section]);

  const sections: Section[] = [
    { id: 'account', title: S.settings.account, Component: AccountSection },
    ...MODULES.flatMap((m) => m.settings ?? []),
    { id: 'mcp', title: S.settings.mcp, Component: McpSection },
    { id: 'about', title: S.settings.about, Component: AboutSection },
  ];

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto flex max-w-prose flex-col gap-8 px-6 pb-16 pt-4">
        <h1 className="wd-text-module-title text-ink">{S.settings.title}</h1>
        {sections.map(({ id, title, Component }, i) => (
          <section key={id} aria-labelledby={`settings-${id}`}>
            <h2 id={`settings-${id}`} tabIndex={-1} className="wd-text-section-title inline-block text-ink">
              {title}
              <RoughUnderline seed={50 + i} className="text-ink" />
            </h2>
            <div className="mt-3">
              <Component />
            </div>
          </section>
        ))}
      </div>
    </div>
  );
}
