import { useDeferredValue, useId, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Choice, OptionBar, Panes, Toggle } from '../components/Options';
import { CopyIconButton, IconPaneButton, TextPane } from '../components/TextPane';
import { position } from '../lib/text';
import { useToolState, type ToolChoices } from '../store';
import { decodeUrl, encodeUrl, urlParts, type UrlKind, type UrlParts } from './logic';

type Mode = 'encode' | 'decode';

const DEFAULTS = { input: '', mode: 'encode' as Mode, kind: 'component' as UrlKind, plus: false };
const PERSIST = ['mode', 'kind', 'plus'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { mode: ['encode', 'decode'], kind: ['component', 'whole'] };
const SAMPLES: Record<Mode, string> = {
  encode: 'https://an:secret@ví-dụ.example.com:8443/tài liệu/báo cáo.pdf?q=Xin chào&tag=a&tag=b&next=/home?x=1#trang 2',
  decode: 'https://example.com/t%C3%A0i%20li%E1%BB%87u?q=Xin+ch%C3%A0o%2C+th%E1%BA%BF+gi%E1%BB%9Bi&tag=a&tag=b&next=%2Fhome%3Fx%3D1#trang%202',
};

/** An icon button that copies `text` and shows a tick for a moment. */
function PartRow({ name, value, code = false }: { name: string; value: string; code?: boolean }) {
  return (
    <tr className="border-b-thin border-ink-faint">
      <th scope="row" className={code ? 'wd-text-code w-48 break-all py-1 pr-4 text-left align-top font-normal text-ink' : 'wd-text-label w-48 py-1 pr-4 text-left align-top font-normal text-ink-muted'}>
        {name}
      </th>
      <td className="wd-text-code break-all py-1 align-top text-ink">{value}</td>
      <td className="w-10 py-half text-right align-top">
        <CopyIconButton text={value} label={S.tool.url.copyPart(name)} />
      </td>
    </tr>
  );
}

/** The URL's scheme, user, password, host, port, path, query parameters and fragment, decoded, each copyable. */
function PartsTable({ parts }: { parts: UrlParts }) {
  const t = S.tool.url;
  const id = useId();
  const before: [string, string][] = [
    [t.scheme, parts.scheme],
    [t.user, parts.user],
    [t.password, parts.password],
    [t.host, parts.host],
    [t.port, parts.port],
    [t.path, parts.path],
  ];
  return (
    <section aria-labelledby={id} className="flex flex-col">
      <h3 id={id} className="field-label">
        {t.parts}
      </h3>
      <table className="w-full table-fixed">
        <tbody>
          {before
            .filter(([, value]) => value)
            .map(([name, value]) => (
              <PartRow key={name} name={name} value={value} />
            ))}
        </tbody>
        {parts.query.length > 0 && (
          <tbody>
            <tr className="border-b-thin border-ink-faint">
              <th scope="rowgroup" colSpan={3} className="wd-text-label pb-1 pt-3 text-left font-normal text-ink-muted">
                {t.query(parts.query.length)}
              </th>
            </tr>
            {parts.query.map(([name, value], i) => (
              <PartRow key={i} name={name} value={value} code />
            ))}
          </tbody>
        )}
        {parts.fragment && (
          <tbody>
            <PartRow name={t.fragment} value={parts.fragment} />
          </tbody>
        )}
      </table>
    </section>
  );
}

/** URL: percent-encode or decode a component or a whole URL; an absolute URL is also shown taken apart. */
export default function UrlTool() {
  const t = S.tool.url;
  const [state, patch] = useToolState('url', DEFAULTS, PERSIST, CHOICES);
  const input = useDeferredValue(state.input);
  const result = useMemo(() => {
    if (state.mode === 'encode') {
      const r = encodeUrl(input, state.kind);
      if (r.ok) return { output: r.text, error: undefined };
      const { line, column } = position(input, r.index);
      return { output: '', error: S.tools.errorAt(line, column, t.errors.loneSurrogate) };
    }
    const r = decodeUrl(input, state.kind, state.plus);
    if (r.ok) return { output: r.text, error: undefined };
    const { line, column } = position(input, r.error.index);
    const message = r.error.code === 'badPercent' ? t.errors.badPercent(r.error.found) : t.errors.badUtf8(r.error.found);
    return { output: '', error: S.tools.errorAt(line, column, message) };
  }, [input, state.mode, state.kind, state.plus, t]);
  // The input when it is a URL; when decoding, else what it decodes to (a URL that was encoded as a component).
  const parts = useMemo(
    () => urlParts(input) ?? (state.mode === 'decode' && result.output ? urlParts(result.output) : null),
    [input, state.mode, result.output],
  );
  const hint =
    state.mode === 'encode'
      ? state.kind === 'component'
        ? t.hints.encodeComponent
        : t.hints.encodeWhole
      : state.kind === 'component'
        ? t.hints.decodeComponent
        : t.hints.decodeWhole;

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
        <Choice
          label={t.kind}
          value={state.kind}
          options={[
            { value: 'component', label: t.component },
            { value: 'whole', label: t.whole },
          ]}
          onChange={(kind) => patch({ kind })}
        />
        {state.mode === 'decode' && <Toggle label={t.plus} checked={state.plus} onChange={(plus) => patch({ plus })} />}
      </OptionBar>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={state.mode === 'encode' ? t.encodePlaceholder : t.decodePlaceholder}
          sample={SAMPLES[state.mode]}
          rows={8}
          error={result.error}
          hint={hint}
        />
        <TextPane
          label={S.tools.output}
          value={result.output}
          rows={8}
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
      {parts && <PartsTable parts={parts} />}
    </div>
  );
}
