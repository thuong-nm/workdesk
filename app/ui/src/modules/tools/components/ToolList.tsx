import { useRef, type KeyboardEvent } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { GROUPS, type ToolDef, type ToolId } from '../registry';

const STEP: Record<string, number> = { ArrowDown: 1, ArrowUp: -1 };

/**
 * The left pane: the tools that match the search, under their group's name, in a sunken column that scrolls on its
 * own. Up / Down (Home / End) move through them and open the one reached, like the note list.
 */
export function ToolList({ tools, current, onOpen }: { tools: readonly ToolDef[]; current: ToolId; onOpen: (id: ToolId) => void }) {
  const listRef = useRef<HTMLDivElement>(null);
  const tabbable = tools.some((t) => t.id === current) ? current : tools[0]?.id;

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (!(e.key in STEP) && e.key !== 'Home' && e.key !== 'End') return;
    if (tools.length === 0) return;
    const from = (e.target as HTMLElement).closest<HTMLElement>('[data-tool]')?.dataset.tool;
    const i = tools.findIndex((t) => t.id === from);
    let next: number;
    if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = tools.length - 1;
    else next = i < 0 ? 0 : Math.min(tools.length - 1, Math.max(0, i + STEP[e.key]));
    e.preventDefault();
    const id = tools[next].id;
    onOpen(id);
    listRef.current?.querySelector<HTMLElement>(`[data-tool="${id}"]`)?.focus();
  };

  return (
    <div ref={listRef} onKeyDown={onKeyDown} className="flex min-h-0 flex-col gap-3 overflow-y-auto p-3">
      {GROUPS.map((group) => {
        const inGroup = tools.filter((t) => t.group === group);
        if (inGroup.length === 0) return null;
        return (
          <section key={group} aria-label={S.tools.groups[group]}>
            <h2 className="wd-text-pencil-note px-3 pb-1 text-ink-muted">{S.tools.groups[group]}</h2>
            <ul className="flex flex-col gap-half">
              {inGroup.map((t) => {
                const selected = t.id === current;
                return (
                  <li key={t.id}>
                    <button
                      type="button"
                      data-tool={t.id}
                      tabIndex={t.id === tabbable ? 0 : -1}
                      aria-current={selected ? 'page' : undefined}
                      title={S.tool[t.id].description}
                      onClick={() => onOpen(t.id)}
                      className={cn(
                        'wd-text-body block w-full truncate rounded-sketch-1 px-3 py-1h text-left text-ink',
                        selected ? 'sketchy bg-surface' : 'border border-transparent hover:bg-surface',
                      )}
                    >
                      {S.tool[t.id].name}
                    </button>
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </div>
  );
}
