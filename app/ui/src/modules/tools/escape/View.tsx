import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Choice, OptionBar, Panes, SelectOption, Toggle } from '../components/Options';
import { IconPaneButton, TextPane } from '../components/TextPane';
import { position } from '../lib/text';
import { useToolState, type ToolChoices } from '../store';
import {
  escapeText,
  FORMATS,
  QUOTED,
  unescapeText,
  type EscapeFormat,
  type EscapeOptions,
  type Quote,
  type UnescapeError,
  type UnicodeStyle,
} from './logic';

type Mode = 'escape' | 'unescape';

const DEFAULTS = { input: '', mode: 'escape' as Mode, format: 'json' as EscapeFormat, quote: 'double' as Quote, unicode: 'u4' as UnicodeStyle, wrap: false };
const PERSIST = ['mode', 'format', 'quote', 'unicode', 'wrap'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { mode: ['escape', 'unescape'], format: FORMATS, quote: ['single', 'double', 'backtick'], unicode: ['u4', 'braces'] };

const SAMPLE = 'Tên: "Nguyễn Văn An", it\'s 50% off!\n\tC:\\Users\\an\\notes.txt <b>Tom & Jerry</b> (1+1)*2? ${total} 你好 \u{20BB7}';

/** The escapes a format has, for "… is not an escape here" (technical, the same in every language). */
const VALID_ESCAPES: Partial<Record<EscapeFormat, string>> = {
  json: '\\" \\\\ \\/ \\b \\f \\n \\r \\t \\uXXXX',
  regex: '\\. \\* \\+ \\? \\( \\) \\[ \\] \\{ \\} \\| \\^ \\$ \\/ \\- \\\\ \\n \\r \\t \\f \\v \\0 \\xHH \\uXXXX \\u{…} \\cX',
};

/** What is wrong with the escaped text, where it is. */
function errorText(input: string, e: UnescapeError, format: EscapeFormat): string {
  const t = S.tool.escape.errors;
  const message = {
    loneBackslash: t.loneBackslash,
    badEscape: t.badEscape(e.found, VALID_ESCAPES[format] ?? ''),
    badUnicode: format === 'json' ? t.badUnicode(e.found) : t.badUnicodeBraces(e.found),
    badHex: t.badHex(e.found),
    badCodePoint: t.badCodePoint(e.found),
    octal: t.octal(e.found),
    regexClass: t.regexClass(e.found),
    loneQuote: t.loneQuote,
    unclosedQuote: t.unclosedQuote,
    afterQuote: t.afterQuote(e.found),
    unknownEntity: t.unknownEntity(e.found),
    entityNoSemicolon: t.entityNoSemicolon(e.found),
    badCharRef: t.badCharRef(e.found),
  }[e.code];
  const { line, column } = position(input, e.index);
  return S.tools.errorAt(line, column, message);
}

/** The line under the input: what the format does, in each direction. */
const HINTS: Record<Mode, Partial<Record<EscapeFormat, keyof typeof S.tool.escape.hints>>> = {
  escape: { csv: 'csv', xml: 'xml', regex: 'regex', unicode: 'unicode' },
  unescape: { json: 'quoted', js: 'quoted', sql: 'quoted', csv: 'csvBack', xml: 'xml', unicode: 'unicodeBack' },
};

/** Escape / Unescape: text for a string literal, a CSV field, XML, a regex or \u escapes; malformed escapes say where. */
export default function EscapeTool() {
  const t = S.tool.escape;
  const [state, patch] = useToolState('escape', DEFAULTS, PERSIST, CHOICES);
  const input = useDeferredValue(state.input);
  const options: EscapeOptions = useMemo(
    () => ({ format: state.format, quote: state.quote, unicode: state.unicode, wrap: state.wrap }),
    [state.format, state.quote, state.unicode, state.wrap],
  );
  const result = useMemo(() => {
    if (state.mode === 'escape') return { output: escapeText(input, options), error: undefined };
    const r = unescapeText(input, options);
    return r.ok ? { output: r.text, error: undefined } : { output: '', error: errorText(input, r.error, options.format) };
  }, [input, state.mode, options]);
  // The unescape example is the escape example escaped, so it always fits the format and its options.
  const sample = state.mode === 'escape' ? SAMPLE : escapeText(SAMPLE, options);
  const hint = HINTS[state.mode][state.format];

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={S.tools.mode}
          value={state.mode}
          options={[
            { value: 'escape', label: t.escape },
            { value: 'unescape', label: t.unescape },
          ]}
          onChange={(mode) => patch({ mode })}
        />
        <SelectOption
          label={t.format}
          value={state.format}
          options={FORMATS.map((f) => ({ value: f, label: t.formats[f] }))}
          onChange={(format) => patch({ format })}
          className="w-48"
        />
        {state.format === 'js' && (
          <Choice
            label={t.quote}
            value={state.quote}
            options={[
              { value: 'single', label: "' '" },
              { value: 'double', label: '" "' },
              { value: 'backtick', label: '` `' },
            ]}
            onChange={(quote) => patch({ quote })}
          />
        )}
        {state.format === 'unicode' && state.mode === 'escape' && (
          <Choice
            label={t.unicodeStyle}
            value={state.unicode}
            options={[
              { value: 'u4', label: '\\uXXXX' },
              { value: 'braces', label: '\\u{…}' },
            ]}
            onChange={(unicode) => patch({ unicode })}
          />
        )}
        {QUOTED.has(state.format) && state.mode === 'escape' && <Toggle label={t.wrap} checked={state.wrap} onChange={(wrap) => patch({ wrap })} />}
      </OptionBar>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={state.mode === 'escape' ? t.placeholder : t.unescapePlaceholder}
          sample={sample}
          error={result.error}
          hint={hint && t.hints[hint]}
        />
        <TextPane
          label={S.tools.output}
          value={result.output}
          actions={
            <IconPaneButton
              icon="undo"
              label={S.tools.swap}
              disabled={!result.output}
              onClick={() => patch({ input: result.output, mode: state.mode === 'escape' ? 'unescape' : 'escape' })}
            />
          }
        />
      </Panes>
    </div>
  );
}
