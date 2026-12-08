import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Choice, OptionBar, Panes } from '../components/Options';
import { IconPaneButton, TextPane } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { decodeHtml, encodeHtml, unknownEntities, type HtmlScope } from './logic';

type Mode = 'encode' | 'decode';

const DEFAULTS = { input: '', mode: 'encode' as Mode, scope: 'basic' as HtmlScope };
const PERSIST = ['mode', 'scope'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { mode: ['encode', 'decode'], scope: ['basic', 'all'] };
const SAMPLES: Record<Mode, string> = {
  encode: '<p class="note">Tom & Jerry\'s café — 5 > 3, “quoted” 你好 \u{20BB7}</p>',
  decode: '&lt;p class=&quot;note&quot;&gt;Tom &amp; Jerry&#39;s caf&eacute; &mdash; 5 &gt; 3, &ldquo;quoted&rdquo; &#x4F60;&#22909; &#x20BB7;&lt;/p&gt;',
};

/** HTML: encode the characters HTML needs (or every non-ASCII one too) as entities, or decode every entity. */
export default function HtmlTool() {
  const t = S.tool.html;
  const [state, patch] = useToolState('html', DEFAULTS, PERSIST, CHOICES);
  const input = useDeferredValue(state.input);
  const result = useMemo(() => {
    if (state.mode === 'encode') return { output: encodeHtml(input, state.scope), unknown: [] };
    return { output: decodeHtml(input), unknown: unknownEntities(input) };
  }, [input, state.mode, state.scope]);

  const shown = result.unknown.slice(0, 5).join(', ') + (result.unknown.length > 5 ? ', …' : '');
  const hint = state.mode === 'decode' ? (result.unknown.length > 0 ? t.unknown(shown) : t.decodeHint) : state.scope === 'basic' ? t.basicHint : t.allHint;

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={S.tools.mode}
          value={state.mode}
          options={[
            { value: 'encode', label: S.tools.encode },
            { value: 'decode', label: S.tools.decode },
          ]}
          onChange={(mode) => patch({ mode })}
        />
        {state.mode === 'encode' && (
          <Choice
            label={t.characters}
            value={state.scope}
            options={[
              { value: 'basic', label: t.basic },
              { value: 'all', label: t.all },
            ]}
            onChange={(scope) => patch({ scope })}
          />
        )}
      </OptionBar>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={state.mode === 'encode' ? t.encodePlaceholder : t.decodePlaceholder}
          sample={SAMPLES[state.mode]}
          hint={hint}
        />
        <TextPane
          label={S.tools.output}
          value={result.output}
          actions={
            <IconPaneButton
              icon="undo"
              label={S.tools.swap}
              disabled={!result.output}
              onClick={() => patch({ input: result.output, mode: state.mode === 'encode' ? 'decode' : 'encode' })}
            />
          }
        />
      </Panes>
    </div>
  );
}
