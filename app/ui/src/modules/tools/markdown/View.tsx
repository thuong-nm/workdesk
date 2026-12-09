import { useDeferredValue, useId, useMemo } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { MarkdownView } from '@/components/editor';
import { Choice, OptionBar, Panes } from '../components/Options';
import { CopyButton, PaneButton, TextPane } from '../components/TextPane';
import { saveFile } from '../lib/files';
import { useToolState, type ToolChoices } from '../store';
import { countWords, documentTitle, fileNameFor, htmlDocument, markdownToHtml } from './logic';

type View = 'split' | 'preview';

const DEFAULTS = { input: '', view: 'split' as View };
const PERSIST = ['view'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { view: ['split', 'preview'] };

/** Markdown Preview: the source beside the page it makes, rendered as Notes renders it; its HTML to copy or save. */
export default function MarkdownTool() {
  const t = S.tool.markdown;
  const [state, patch] = useToolState('markdown', DEFAULTS, PERSIST, CHOICES);
  const source = useDeferredValue(state.input);
  const words = useMemo(() => countWords(source), [source]);
  const previewId = useId();

  // Copying and saving take the text as typed, not the preview's deferred copy of it.
  const save = () => {
    const title = documentTitle(state.input, t.untitled);
    void saveFile(`${fileNameFor(title, t.untitled)}.html`, htmlDocument(markdownToHtml(state.input), title, dateLocale() ?? 'en'), [
      { name: 'HTML', extensions: ['html', 'htm'] },
    ]);
  };

  const preview = (
    <section aria-labelledby={previewId} className="flex min-w-0 flex-col">
      <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
        <h3 id={previewId} className="field-label mb-0">
          {t.preview}
        </h3>
        {source.trim() && <span className="wd-text-pencil-note text-ink-muted">{t.words(words)}</span>}
        <div className="ml-auto flex flex-wrap items-center">
          {/* The HTML is made when clicked, not on every keystroke. */}
          <CopyButton text={() => markdownToHtml(state.input)} label={t.copyHtml} disabled={!state.input.trim()} />
          <PaneButton disabled={!state.input.trim()} onClick={save}>
            {t.saveHtml}
          </PaneButton>
        </div>
      </div>
      <div className="min-h-72 min-w-0 overflow-x-auto rounded-swash border border-field-line bg-surface p-4">
        {source.trim() ? <MarkdownView source={source} /> : <p className="wd-text-body text-ink-muted">{state.view === 'split' ? t.emptyPreview : t.emptyPreviewOnly}</p>}
      </div>
    </section>
  );

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={t.view}
          value={state.view}
          options={[
            { value: 'split', label: t.split },
            { value: 'preview', label: t.previewOnly },
          ]}
          onChange={(view) => patch({ view })}
        />
      </OptionBar>
      {state.view === 'split' ? (
        <Panes>
          <TextPane
            label={t.source}
            value={state.input}
            onChange={(text) => patch({ input: text })}
            placeholder={t.placeholder}
            sample={t.sample}
            rows={20}
            hint={t.hint}
          />
          {preview}
        </Panes>
      ) : (
        preview
      )}
    </div>
  );
}
