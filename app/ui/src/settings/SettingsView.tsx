import { useEffect, useRef, type KeyboardEvent } from 'react';
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { useApp } from '@/stores/app';
import { useUpdater } from '@/stores/updater';
import { MODULES } from '@/modules';
import type { ModuleSettingsSection } from '@/modules/types';
import { RoughUnderline } from '@/components/sketch/rough';
import { AboutSection } from './AboutSection';
import { AccountSection } from './AccountSection';
import { AppearanceSection } from './AppearanceSection';
import { McpSection } from './McpSection';

interface SettingsTab {
  id: string;
  title: string;
  sections: ModuleSettingsSection[];
}

/** Account, Appearance, one tab per module with settings (Board → Types), Claude (MCP), About. */
const TABS: SettingsTab[] = [
  { id: 'account', title: S.settings.account, sections: [{ id: 'account', title: S.settings.account, Component: AccountSection }] },
  { id: 'appearance', title: S.settings.appearance, sections: [{ id: 'theme', title: S.settings.theme, Component: AppearanceSection }] },
  ...MODULES.filter((m) => m.settings?.length).map((m) => ({ id: m.id, title: m.name, sections: m.settings ?? [] })),
  { id: 'claude', title: S.settings.claude, sections: [{ id: 'mcp', title: S.settings.mcp, Component: McpSection }] },
  { id: 'about', title: S.settings.about, sections: [{ id: 'about', title: S.settings.about, Component: AboutSection }] },
];

/** The tab that holds a tab or section id (`view.section`, e.g. 'account' from the sidebar sync indicator). */
const tabFor = (id: string) => TABS.find((t) => t.id === id || t.sections.some((s) => s.id === id));

const KEY_STEP: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1 };

/** Settings, split into tabs like the dividers of a notebook. The tab stays as it was when you come back. */
export function SettingsView() {
  const info = useApp((s) => s.info);
  const loadInfo = useApp((s) => s.loadInfo);
  const view = useApp((s) => s.view);
  const tabId = useApp((s) => s.settingsTab);
  const setTab = useApp((s) => s.setSettingsTab);
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  useEffect(() => {
    if (!info) void loadInfo();
    if (!useUpdater.getState().support) void useUpdater.getState().loadSupport();
  }, [info, loadInfo]);

  // Opened for one section (sidebar sync indicator → Account): show its tab and focus it.
  const section = view.kind === 'settings' ? view.section : undefined;
  useEffect(() => {
    const target = section ? tabFor(section) : undefined;
    if (!target) return;
    setTab(target.id);
    tabRefs.current[target.id]?.focus();
  }, [view, section, setTab]);

  const current = tabFor(tabId) ?? TABS[0];

  // Tab list keys: Left / Right move and show the tab (wrapping), Home / End jump.
  const onKeyDown = (e: KeyboardEvent) => {
    const i = TABS.indexOf(current);
    let next: number | null = null;
    if (e.key in KEY_STEP) next = (i + KEY_STEP[e.key] + TABS.length) % TABS.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = TABS.length - 1;
    if (next === null) return;
    e.preventDefault();
    setTab(TABS[next].id);
    tabRefs.current[TABS[next].id]?.focus();
  };

  // A tab with one section of the same name needs no heading of its own (Account, About).
  const headed = current.sections.length > 1 || current.sections[0]?.title !== current.title;

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto flex max-w-prose flex-col gap-6 px-6 pb-16 pt-4">
        <header className="flex flex-wrap items-center gap-x-5 gap-y-2 border-b-thin border-dashed border-ink-faint pb-3">
          <h1 className="wd-text-module-title text-ink">{S.settings.title}</h1>
          <div role="tablist" aria-label={S.settings.tabs} onKeyDown={onKeyDown} className="flex flex-wrap items-center gap-1">
            {TABS.map((t) => {
              const selected = t.id === current.id;
              return (
                <button
                  key={t.id}
                  ref={(el) => {
                    tabRefs.current[t.id] = el;
                  }}
                  id={`settings-tab-${t.id}`}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  aria-controls={`settings-panel-${t.id}`}
                  tabIndex={selected ? 0 : -1}
                  onClick={() => setTab(t.id)}
                  className={cn('wd-text-label px-2 py-1', selected ? 'text-ink' : 'text-ink-muted hover:text-ink')}
                >
                  <span className={cn('rounded-swash px-1', selected && 'bg-highlight-yellow text-on-highlight')}>{t.title}</span>
                </button>
              );
            })}
          </div>
        </header>
        <div
          key={current.id}
          role="tabpanel"
          id={`settings-panel-${current.id}`}
          aria-labelledby={`settings-tab-${current.id}`}
          tabIndex={0}
          className="flex flex-col gap-8"
        >
          {current.sections.map(({ id, title, Component }, i) =>
            headed ? (
              <section key={id} aria-labelledby={`settings-${id}`}>
                <h2 id={`settings-${id}`} className="wd-text-section-title inline-block text-ink">
                  {title}
                  <RoughUnderline seed={50 + i} className="text-ink" />
                </h2>
                <div className="mt-3">
                  <Component />
                </div>
              </section>
            ) : (
              <Component key={id} />
            ),
          )}
        </div>
      </div>
    </div>
  );
}
