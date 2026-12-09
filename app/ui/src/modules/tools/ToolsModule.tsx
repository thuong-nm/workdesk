import { lazy, Suspense, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { ErrorBoundary } from '@/components/states/ErrorBoundary';
import { LoadingState, StateMessage } from '@/components/states/States';
import { findTool, TOOLS, type ToolDef, type ToolId } from './registry';
import { useTools } from './store';
import { ToolList } from './components/ToolList';
import { fold } from './lib/text';

/** Each tool's view, loaded the first time it is opened (with the libraries it needs). */
const VIEWS = Object.fromEntries(TOOLS.map((t) => [t.id, lazy(t.load)])) as Record<ToolId, ReturnType<typeof lazy>>;

/** The tools whose name, description or keywords hold every word of `query`. */
export function matchTools(tools: readonly ToolDef[], query: string): ToolDef[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return [...tools];
  return tools.filter((t) => {
    const text = S.tool[t.id];
    const haystack = fold(`${text.name} ${text.description} ${t.keywords} ${t.id}`);
    return words.every((w) => haystack.includes(w));
  });
}

function ToolsHeader() {
  const query = useTools((s) => s.query);
  const setQuery = useTools((s) => s.setQuery);
  return (
    <header className="flex min-h-16 flex-wrap items-center gap-x-5 gap-y-3 px-4 pb-3 pt-4">
      <h1 className="wd-text-module-title text-ink">{S.tools.title}</h1>
      <div role="search" className="flex min-w-0 flex-1 items-center">
        <div className="relative min-w-32 max-w-72 flex-1">
          <Icon name="search" className="pointer-events-none absolute left-0 top-2 size-4 text-ink-muted" />
          <input
            type="search"
            aria-label={S.tools.search}
            placeholder={S.tools.searchPlaceholder}
            className="field pl-6"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && query) {
                e.stopPropagation();
                setQuery('');
              }
            }}
          />
        </div>
      </div>
    </header>
  );
}

/** The open tool: its name and description, then the tool itself. */
function OpenTool({ id }: { id: ToolId }) {
  const text = S.tool[id];
  const View = VIEWS[id];
  return (
    <section aria-labelledby="tool-title" className="tool-literal min-w-0 flex-1 overflow-y-auto pr-1">
      <div className="flex flex-col gap-4 pb-6">
        <div>
          <h2 id="tool-title" className="wd-text-section-title text-ink">
            {text.name}
          </h2>
          <p className="wd-text-body text-ink-muted">{text.description}</p>
        </div>
        <ErrorBoundary resetKey={id}>
          <Suspense fallback={<LoadingState title={S.tools.loadingTool} />}>
            <View />
          </Suspense>
        </ErrorBoundary>
      </div>
    </section>
  );
}

/**
 * The Tools module: small utilities for development work (formatters, encoders, converters, generators, testers).
 * They run in the UI, offline; nothing typed into them is saved or sent (DECISIONS D130).
 */
export function ToolsModule() {
  const current = useTools((s) => s.current);
  const query = useTools((s) => s.query);
  const open = useTools((s) => s.open);
  const setQuery = useTools((s) => s.setQuery);
  // `S` is read when rendering, so a language switch re-filters with the new names.
  const tools = useMemo(() => matchTools(TOOLS, query), [query]);
  const id = findTool(current).id;

  return (
    <div className="flex h-full flex-col">
      <ToolsHeader />
      <div className="flex min-h-0 flex-1 gap-4 px-4 pb-4">
        <nav aria-label={S.tools.list} className="flex w-64 shrink-0 flex-col rounded-sketch-2 bg-surface-sunken xl:w-72">
          {tools.length > 0 ? (
            <ToolList tools={tools} current={id} onOpen={open} />
          ) : (
            <StateMessage
              picture="search"
              title={S.tools.noMatchesTitle}
              detail={S.tools.noMatchesDetail(query.trim())}
              action={
                <Button size="sm" onClick={() => setQuery('')}>
                  {S.tools.clearSearch}
                </Button>
              }
              className="min-h-0 flex-1 overflow-y-auto px-3"
            />
          )}
          <p className="wd-text-caption mt-auto border-t-thin border-dashed border-ink-faint p-3 text-ink-muted">{S.tools.privacy}</p>
        </nav>
        <OpenTool id={id} />
      </div>
    </div>
  );
}
