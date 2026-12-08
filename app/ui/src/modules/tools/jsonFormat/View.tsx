import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Choice, OptionBar, Panes, Toggle } from '../components/Options';
import { TextPane } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { formatJson, MAX_DEPTH, type Indent, type JsonError } from './logic';

type Mode = 'format' | 'minify';

const DEFAULTS = { input: '', mode: 'format' as Mode, indent: '2' as Indent, sortKeys: false };
const PERSIST = ['mode', 'indent', 'sortKeys'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { mode: ['format', 'minify'], indent: ['2', '4', 'tab'] };

const SAMPLE =
  '{"id":12345678901234567890,"name":"Workdesk","price":1.50,"tags":["board","notes"],"owner":null,"active":true,"size":{"w":1280,"h":820}}';

/** The error in words, where it is. */
export function jsonErrorText(e: JsonError): string {
  const t = S.tool.jsonFormat.errors;
  const found = e.found ?? '';
  const message = {
    empty: t.empty,
    unexpectedEnd: t.unexpectedEnd,
    unexpectedChar: t.unexpectedChar(found),
    expectedValue: t.expectedValue(found),
    expectedKey: t.expectedKey(found),
    singleQuotes: t.singleQuotes,
    expectedColon: t.expectedColon(found),
    expectedCommaOrEnd: t.expectedCommaOrEnd(found, e.closer ?? '}'),
    trailingComma: t.trailingComma,
    comment: t.comment,
    badString: t.badString,
    badEscape: t.badEscape,
    badNumber: t.badNumber,
    trailingText: t.trailingText(found),
    tooDeep: t.tooDeep(MAX_DEPTH),
  }[e.code];
  return S.tools.errorAt(e.line, e.column, message);
}

/** JSON: format (2 / 4 spaces or a tab) or minify, keys sorted or as written; the error says where and how to fix it. */
export default function JsonFormatTool() {
  const t = S.tool.jsonFormat;
  const [state, patch] = useToolState('jsonFormat', DEFAULTS, PERSIST, CHOICES);
  // Typing stays fluid on a big document: the output follows a moment later.
  const input = useDeferredValue(state.input);
  const result = useMemo(
    () => formatJson(input, { indent: state.mode === 'minify' ? null : state.indent, sortKeys: state.sortKeys }),
    [input, state.mode, state.indent, state.sortKeys],
  );

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={S.tools.mode}
          value={state.mode}
          options={[
            { value: 'format', label: t.format },
            { value: 'minify', label: t.minify },
          ]}
          onChange={(mode) => patch({ mode })}
        />
        {state.mode === 'format' && (
          <Choice
            label={t.indent}
            value={state.indent}
            options={[
              { value: '2', label: t.spaces(2) },
              { value: '4', label: t.spaces(4) },
              { value: 'tab', label: t.tab },
            ]}
            onChange={(indent) => patch({ indent })}
          />
        )}
        <Toggle label={t.sortKeys} checked={state.sortKeys} onChange={(sortKeys) => patch({ sortKeys })} />
      </OptionBar>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={t.placeholder}
          sample={SAMPLE}
          wrap={false}
          rows={20}
          error={result.ok ? undefined : jsonErrorText(result.error)}
        />
        <TextPane label={S.tools.output} value={result.ok ? result.text : ''} wrap={false} rows={20} hint={result.ok && result.text ? t.valid : undefined} />
      </Panes>
    </div>
  );
}
