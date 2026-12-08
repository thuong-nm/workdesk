import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Choice, OptionBar, Panes, Toggle } from '../components/Options';
import { IconPaneButton, TextPane } from '../components/TextPane';
import { position } from '../lib/text';
import { useToolState, type ToolChoices } from '../store';
import { decodeBase64Text, encodeBase64Text } from './logic';

type Mode = 'encode' | 'decode';

const DEFAULTS = { input: '', mode: 'encode' as Mode, urlSafe: false };
const PERSIST = ['mode', 'urlSafe'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { mode: ['encode', 'decode'] };
const SAMPLES: Record<Mode, string> = { encode: 'Xin chào, Workdesk! 你好', decode: 'WGluIGNow6BvLCBXb3JrZGVzayEg5L2g5aW9' };

/** Base64 Text: encode (standard or URL-safe) or decode; "Use the output as input" flips the mode. */
export default function Base64TextTool() {
  const t = S.tool.base64Text;
  const [state, patch] = useToolState('base64Text', DEFAULTS, PERSIST, CHOICES);
  const input = useDeferredValue(state.input);
  const result = useMemo(() => {
    if (state.mode === 'encode') return { output: encodeBase64Text(input, state.urlSafe), error: undefined };
    const decoded = decodeBase64Text(input);
    if (decoded.ok) return { output: decoded.text, error: undefined };
    if (decoded.error === 'badChar') {
      const { line, column } = position(input, decoded.index);
      return { output: '', error: S.tools.errorAt(line, column, t.errors.badChar(decoded.char)) };
    }
    return { output: '', error: t.errors[decoded.error] };
  }, [input, state.mode, state.urlSafe, t]);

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
        {state.mode === 'encode' && <Toggle label={t.urlSafe} checked={state.urlSafe} onChange={(urlSafe) => patch({ urlSafe })} />}
      </OptionBar>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={state.mode === 'encode' ? t.encodePlaceholder : t.decodePlaceholder}
          sample={SAMPLES[state.mode]}
          mono={state.mode === 'decode'}
          error={result.error}
          hint={state.mode === 'decode' ? t.decodeHint : undefined}
        />
        <TextPane
          label={S.tools.output}
          value={result.output}
          mono={state.mode === 'encode'}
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
