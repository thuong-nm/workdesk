import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Choice, OptionBar, Panes } from '../components/Options';
import { IconPaneButton, TextPane } from '../components/TextPane';
import { jsonErrorText } from '../jsonFormat/errors';
import { useToolState, type ToolChoices } from '../store';
import { convert, type Direction, type Indent, type YamlError } from './logic';

const DEFAULTS = { input: '', direction: 'jsonToYaml' as Direction, indent: '2' as Indent };
const PERSIST = ['direction', 'indent'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { direction: ['jsonToYaml', 'yamlToJson'], indent: ['2', '4'] };

const SAMPLES: Record<Direction, string> = {
  jsonToYaml:
    '{"name":"Workdesk","version":"1.8.0","id":12345678901234567890,"price":1.50,"tags":["board","notes"],"owner":null,"active":true,"window":{"width":1280,"height":820}}',
  yamlToJson: [
    '# Two services that share their defaults',
    'defaults: &defaults',
    '  replicas: 2',
    '  timeout: 1.50',
    'services:',
    '  web:',
    '    <<: *defaults',
    '    image: workdesk/web',
    '    ports: [80, 443]',
    '  worker:',
    '    <<: *defaults',
    '    replicas: 4',
    '    id: 12345678901234567890',
    '',
  ].join('\n'),
};

/** The YAML error in words, where it is when the library says. */
export function yamlErrorText(e: YamlError): string {
  const t = S.tool.jsonYaml.yamlErrors;
  const detail = e.detail ?? '';
  const message = {
    badIndent: t.badIndent,
    tabIndent: t.tabIndent,
    duplicateKey: t.duplicateKey(detail),
    unclosedQuote: t.unclosedQuote(detail),
    missingValue: t.missingValue,
    unclosedFlow: t.unclosedFlow(detail),
    blockInFlow: t.blockInFlow,
    badEscape: t.badEscape,
    reservedStart: t.reservedStart(detail),
    multilineKey: t.multilineKey,
    unexpected: t.unexpected(detail),
    unknownAlias: t.unknownAlias(detail),
    aliasLimit: t.aliasLimit,
    recursive: t.recursive,
    tooDeep: t.tooDeep,
    other: t.other(detail),
  }[e.code];
  return e.line !== undefined && e.column !== undefined ? S.tools.errorAt(e.line, e.column, message) : message;
}

/** JSON ⇄ YAML: either way, 2 or 4 spaces; "Use the output as input" flips the direction. */
export default function JsonYamlTool() {
  const t = S.tool.jsonYaml;
  const [state, patch] = useToolState('jsonYaml', DEFAULTS, PERSIST, CHOICES);
  const input = useDeferredValue(state.input);
  const result = useMemo(() => convert(input, state.direction, state.indent), [input, state.direction, state.indent]);
  const fromJson = state.direction === 'jsonToYaml';

  const output = result.ok ? result.text : '';
  const error = result.ok ? undefined : 'json' in result ? jsonErrorText(result.json) : yamlErrorText(result.yaml);
  const notes: string[] = [];
  if (result.ok && result.documents !== undefined && result.documents > 1) notes.push(t.documents(result.documents));
  if (result.ok && result.nonFinite) notes.push(t.nonFinite);

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={t.direction}
          value={state.direction}
          options={[
            { value: 'jsonToYaml', label: t.jsonToYaml },
            { value: 'yamlToJson', label: t.yamlToJson },
          ]}
          onChange={(direction) => patch({ direction })}
        />
        <Choice
          label={t.indent}
          value={state.indent}
          options={[
            { value: '2', label: t.spaces(2) },
            { value: '4', label: t.spaces(4) },
          ]}
          onChange={(indent) => patch({ indent })}
        />
      </OptionBar>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={fromJson ? t.jsonPlaceholder : t.yamlPlaceholder}
          sample={SAMPLES[state.direction]}
          wrap={false}
          rows={20}
          error={error}
          hint={fromJson ? undefined : t.yamlHint}
        />
        <TextPane
          label={S.tools.output}
          value={output}
          wrap={false}
          rows={20}
          hint={notes.length > 0 ? notes.join(' ') : undefined}
          actions={
            <IconPaneButton
              icon="undo"
              label={S.tools.swap}
              disabled={!output}
              onClick={() => patch({ input: output, direction: fromJson ? 'yamlToJson' : 'jsonToYaml' })}
            />
          }
        />
      </Panes>
    </div>
  );
}
