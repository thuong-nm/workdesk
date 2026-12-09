import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Choice, OptionBar, Panes, Toggle } from '../components/Options';
import { TextPane } from '../components/TextPane';
import { useToolState, type ToolChoices } from '../store';
import { formatXml, MAX_DEPTH, type Indent, type XmlError } from './logic';

type Mode = 'format' | 'minify';

const DEFAULTS = { input: '', mode: 'format' as Mode, indent: '2' as Indent, keepComments: true };
const PERSIST = ['mode', 'indent', 'keepComments'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { mode: ['format', 'minify'], indent: ['2', '4', 'tab'] };

const SAMPLE =
  '<?xml version="1.0" encoding="UTF-8"?>\n<!-- Orders exported from the shop -->\n' +
  '<orders xmlns:x="urn:example:notes" count=\'2\'><order id="1001" status="paid"><customer>Nguyễn Văn An</customer>' +
  '<items><item sku="A-12" qty="2">Notebook &amp; pen</item><item sku="B-07" qty="1"/></items>' +
  '<note xml:space="preserve">  Leave it at the door,\n  please.  </note><x:label><![CDATA[<fragile> handle with care]]></x:label></order>' +
  '<order id="1002" status="pending"><customer>Lê Thị Bình</customer><items/>' +
  '<message>A gift for <b>Mum</b>, wrapped in <i>blue</i>.</message></order></orders>';

/** The error in words, where it is. */
function xmlErrorText(e: XmlError): string {
  const t = S.tool.xmlFormat.errors;
  const name = e.name ?? '';
  const other = e.other ?? '';
  const message = {
    empty: t.empty,
    noRoot: t.noRoot,
    textBeforeRoot: t.textBeforeRoot,
    textAfterRoot: t.textAfterRoot,
    secondRoot: t.secondRoot(name),
    mismatch: t.mismatch(name, e.openLine ?? e.line, other),
    notClosedBefore: t.notClosedBefore(name, e.openLine ?? e.line, other),
    closeWithoutOpen: t.closeWithoutOpen(name),
    unclosedElement: t.unclosedElement(name),
    badTagStart: t.badTagStart,
    unclosedTag: t.unclosedTag(name),
    badSlash: t.badSlash,
    badCloseTag: t.badCloseTag,
    closeTagJunk: t.closeTagJunk(name),
    badAttrName: t.badAttrName(other),
    attrNeedsSpace: t.attrNeedsSpace(name),
    attrNoValue: t.attrNoValue(name),
    unquotedAttr: t.unquotedAttr(name),
    unclosedAttrValue: t.unclosedAttrValue(name),
    duplicateAttr: t.duplicateAttr(name),
    ltInAttr: t.ltInAttr(name),
    badEntity: t.badEntity,
    badCharRef: t.badCharRef(other),
    cdataEndInText: t.cdataEndInText,
    unclosedComment: t.unclosedComment,
    doubleHyphen: t.doubleHyphen,
    unclosedCdata: t.unclosedCdata,
    cdataOutsideRoot: t.cdataOutsideRoot,
    unclosedPi: t.unclosedPi,
    badPi: t.badPi,
    declNotFirst: t.declNotFirst,
    badMarkup: t.badMarkup,
    unclosedDoctype: t.unclosedDoctype,
    doctypePlace: t.doctypePlace,
    tooDeep: t.tooDeep(MAX_DEPTH),
  }[e.code];
  return S.tools.errorAt(e.line, e.column, message);
}

/**
 * XML: format (2 / 4 spaces or a tab) or minify (comments kept or dropped). Only the whitespace between tags changes;
 * text, attribute values, comments, CDATA and the DOCTYPE stay as written. An error says where and how to fix it.
 */
export default function XmlFormatTool() {
  const t = S.tool.xmlFormat;
  const [state, patch] = useToolState('xmlFormat', DEFAULTS, PERSIST, CHOICES);
  // Typing stays fluid on a big document: the output follows a moment later.
  const input = useDeferredValue(state.input);
  const result = useMemo(
    () =>
      formatXml(input, state.mode === 'minify' ? { mode: 'minify', keepComments: state.keepComments } : { mode: 'format', indent: state.indent }),
    [input, state.mode, state.indent, state.keepComments],
  );
  // An empty input isn't an error yet: the placeholder says what to do.
  const empty = !result.ok && result.error.code === 'empty';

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
        {state.mode === 'format' ? (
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
        ) : (
          <Toggle label={t.keepComments} checked={state.keepComments} onChange={(keepComments) => patch({ keepComments })} />
        )}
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
          error={result.ok || empty ? undefined : xmlErrorText(result.error)}
        />
        <TextPane label={S.tools.output} value={result.ok ? result.text : ''} wrap={false} rows={20} hint={result.ok ? t.valid(result.elements) : undefined} />
      </Panes>
    </div>
  );
}
