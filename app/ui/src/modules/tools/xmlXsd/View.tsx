import { useEffect, useRef, useState } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { toast } from '@/stores/toasts';
import { Icon } from '@/components/sketch/Icon';
import { DropZone, OpenFileButton, type FileKinds } from '../components/FilePick';
import { Panes } from '../components/Options';
import { IconPaneButton, PaneButton, TextPane } from '../components/TextPane';
import { formatBytes } from '../lib/text';
import { useToolState } from '../store';
import { SCHEMA_NAME, schemaLocations, XML_NAME, type Problem, type SchemaFile, type XsdInput, type XsdResult } from './logic';
import { TIMEOUT_MS, XsdRunner, type Outcome } from './runner';

// Nothing is remembered: there are no options, and what is typed stays in memory only (D130).
const DEFAULTS = { xml: '', schema: '', others: [] as SchemaFile[] };

/** A check waits this long after the last keystroke; one that takes longer than SLOW_MS says it is running. */
const DEBOUNCE_MS = 300;
const SLOW_MS = 300;

const SAMPLE_XML = `<?xml version="1.0" encoding="UTF-8"?>
<order id="A-1042">
  <customer>Nguyễn Văn An</customer>
  <item sku="TEA-01" quantity="2">
    <name>Trà sen Tây Hồ</name>
    <price currency="VND">185000</price>
  </item>
  <item sku="CUP-07" quantity="1">
    <name>茶杯</name>
    <price currency="VND">95000</price>
  </item>
  <placed>2026-12-09T08:30:00+07:00</placed>
</order>
`;

const SAMPLE_SCHEMA = `<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:element name="order">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="customer" type="xs:string"/>
        <xs:element name="item" maxOccurs="unbounded">
          <xs:complexType>
            <xs:sequence>
              <xs:element name="name" type="xs:string"/>
              <xs:element name="price">
                <xs:complexType>
                  <xs:simpleContent>
                    <xs:extension base="xs:decimal">
                      <xs:attribute name="currency" type="xs:string" use="required"/>
                    </xs:extension>
                  </xs:simpleContent>
                </xs:complexType>
              </xs:element>
            </xs:sequence>
            <xs:attribute name="sku" type="xs:string" use="required"/>
            <xs:attribute name="quantity" type="xs:positiveInteger" use="required"/>
          </xs:complexType>
        </xs:element>
        <xs:element name="placed" type="xs:dateTime"/>
      </xs:sequence>
      <xs:attribute name="id" type="xs:string" use="required"/>
    </xs:complexType>
  </xs:element>
</xs:schema>
`;

/** What the panes open or take when dropped: XML in any of its uses, or plain text. */
const XML_FILES: FileKinds = {
  accepts: (file) => /\.(xml|xsd|xsl|xslt|wsdl|svg|rss|atom|plist|config|xaml|txt)$/i.test(file.name) || /xml|text\//.test(file.type) || file.type === '',
  get name() {
    return S.tool.xmlXsd.textFiles;
  },
};
const ACCEPT = '.xml,.xsd,.xsl,.xslt,.wsdl,.svg,.txt,text/xml,application/xml';

/** A schemaLocation the tool can supply: a plain file name, not a path or a URL. */
const plainName = (name: string) => !/[/\\:]/.test(name);

/** Checks the input a moment after it last changed, in the tool's worker; the outcome of the input as it is now. */
function useCheck(input: XsdInput): { outcome: Outcome | null; slow: boolean } {
  const runner = useRef<XsdRunner | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [slow, setSlow] = useState(false);

  useEffect(() => {
    const r = new XsdRunner();
    runner.current = r;
    return () => r.dispose();
  }, []);

  const { xml, schema, others } = input;
  const hasXml = xml.trim() !== '';
  useEffect(() => {
    const r = runner.current;
    if (!r) return;
    if (!hasXml) {
      r.cancel();
      return;
    }
    let slowTimer: ReturnType<typeof setTimeout> | undefined;
    const start = setTimeout(() => {
      slowTimer = setTimeout(() => setSlow(true), SLOW_MS);
      r.run({ xml, schema, others }, (done) => {
        clearTimeout(slowTimer);
        setSlow(false);
        setOutcome(done);
      });
    }, DEBOUNCE_MS);
    return () => {
      clearTimeout(start);
      clearTimeout(slowTimer);
    };
  }, [hasXml, xml, schema, others]);

  const current = outcome && outcome.input.xml === xml && outcome.input.schema === schema && outcome.input.others === others;
  return { outcome: hasXml && current ? outcome : null, slow: hasXml && slow };
}

/** Where a problem is, in words: "XML, line 4", "types.xsd, line 2". */
function placeOf(p: Problem): string | null {
  const t = S.tool.xmlXsd;
  const file = p.where.file === 'xml' ? t.files.xml : p.where.file === 'schema' ? t.files.schema : p.where.file === 'other' ? p.where.name : null;
  return file === null ? null : t.at(file, p.line);
}

function ProblemList({ problems, label }: { problems: Problem[]; label: string }) {
  return (
    <ul aria-label={label} className="flex flex-col">
      {problems.map((p, i) => {
        const place = placeOf(p);
        return (
          <li key={i} className="flex flex-col gap-1 border-b-thin border-ink-faint py-2 last:border-b-0">
            <span className="wd-text-pencil-note text-ink-muted">{[place, p.kind].filter(Boolean).join(' · ')}</span>
            <span className="wd-text-body text-ink">{p.message}</span>
            {p.context && (
              <pre className="wd-text-code overflow-x-auto text-ink-muted">{`${p.context.text}\n${p.context.caret}`}</pre>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** The verdict, then each problem with where it is. */
function Report({ outcome }: { outcome: Outcome }) {
  const t = S.tool.xmlXsd;
  if (outcome.kind === 'timeout') {
    return (
      <p role="alert" className="wd-text-body text-danger">
        {t.errors.timeout(TIMEOUT_MS / 1000)}
      </p>
    );
  }
  const r: XsdResult = outcome.result;
  switch (r.kind) {
    case 'valid':
      return (
        <div className="flex flex-col gap-2">
          <p role="status" className="wd-text-body-strong flex items-center gap-2 text-ink">
            <Icon name="check" className="size-4" />
            {r.schema ? t.valid : t.wellFormed}
          </p>
          {r.notes.length > 0 && <ProblemList problems={r.notes} label={t.notes} />}
        </div>
      );
    case 'notWellFormed':
    case 'invalid':
    case 'badSchema':
      return (
        <div className="flex flex-col gap-2">
          <p role="alert" className="wd-text-body-strong text-danger">
            {r.kind === 'notWellFormed' ? t.notWellFormed(r.problems.length) : r.kind === 'invalid' ? t.invalid(r.problems.length) : t.badSchema}
          </p>
          {r.kind === 'badSchema' && r.missing.length > 0 && <p className="wd-text-body text-ink">{t.missing(r.missing)}</p>}
          <ProblemList problems={r.problems} label={t.problems} />
        </div>
      );
    case 'tooBig':
    case 'badName':
    case 'outOfMemory':
    case 'failed':
      return (
        <p role="alert" className="wd-text-body text-danger">
          {r.kind === 'tooBig'
            ? t.errors.tooBig(formatBytes(r.limit, dateLocale()))
            : r.kind === 'badName'
              ? t.errors.badName(r.name)
              : r.kind === 'outOfMemory'
                ? t.errors.outOfMemory
                : t.errors.failed(r.message)}
        </p>
      );
  }
}

/**
 * XML / XSD: the XML is checked as you type by libxml2's xmllint (WebAssembly, in a worker): well-formed, and valid
 * against the schema when there is one. Files the schema includes or imports are added beside it under their names.
 */
export default function XmlXsdTool() {
  const t = S.tool.xmlXsd;
  const [state, patch] = useToolState('xmlXsd', DEFAULTS);
  const { outcome, slow } = useCheck(state);

  const openInto = (key: 'xml' | 'schema') => async (files: File[]) => {
    const file = files[0];
    if (file) patch({ [key]: await file.text() });
  };
  const addOthers = async (files: File[]) => {
    const reserved = files.find((f) => f.name === XML_NAME || f.name === SCHEMA_NAME);
    if (reserved) toast({ title: t.reserved(reserved.name), variant: 'error' });
    const added = await Promise.all(files.filter((f) => f !== reserved).map(async (f) => ({ name: f.name, contents: await f.text() })));
    // A file added again replaces the one of the same name.
    const kept = state.others.filter((o) => !added.some((a) => a.name === o.name));
    if (added.length > 0) patch({ others: [...kept, ...added] });
  };
  const needs = schemaLocations(state.schema).filter((n) => plainName(n) && !state.others.some((o) => o.name === n));
  const fill = () => patch({ xml: SAMPLE_XML, schema: SAMPLE_SCHEMA, others: [] });

  return (
    <div className="flex flex-col gap-4">
      <Panes>
        <DropZone onFiles={(files) => void openInto('xml')(files)} kinds={XML_FILES}>
          <TextPane
            label={t.xml}
            value={state.xml}
            onChange={(xml) => patch({ xml })}
            placeholder={t.xmlPlaceholder}
            wrap={false}
            actions={
              <>
                <OpenFileButton onFile={(f) => void openInto('xml')([f])} accept={ACCEPT} label={t.open} variant="quiet" />
                <PaneButton onClick={fill}>{S.tools.sample}</PaneButton>
              </>
            }
          />
        </DropZone>
        <div className="flex min-w-0 flex-col gap-3">
          <DropZone onFiles={(files) => void openInto('schema')(files)} kinds={XML_FILES}>
            <TextPane
              label={t.schema}
              value={state.schema}
              onChange={(schema) => patch({ schema })}
              placeholder={t.schemaPlaceholder}
              wrap={false}
              actions={<OpenFileButton onFile={(f) => void openInto('schema')([f])} accept={ACCEPT} label={t.open} variant="quiet" />}
            />
          </DropZone>
          <DropZone onFiles={(files) => void addOthers(files)} kinds={XML_FILES} multiple>
            <section aria-label={t.others} className="flex flex-col gap-1">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span className="field-label mb-0">{t.others}</span>
                {state.others.map((o) => (
                  <span key={o.name} className="flex items-center gap-1 rounded-sketch-1 bg-surface-sunken pl-2">
                    <span className="wd-text-code text-ink">{o.name}</span>
                    <IconPaneButton icon="close" label={t.removeOther(o.name)} onClick={() => patch({ others: state.others.filter((x) => x !== o) })} />
                  </span>
                ))}
                <OpenFileButton onFiles={(files) => void addOthers(files)} accept={ACCEPT} label={t.addOthers} variant="quiet" />
              </div>
              <p className="wd-text-caption text-ink-muted">{t.othersHint}</p>
              {needs.length > 0 && <p className="wd-text-caption text-ink">{t.needs(needs)}</p>}
            </section>
          </DropZone>
        </div>
      </Panes>

      <section aria-label={S.tools.output} aria-busy={slow} className="flex flex-col gap-2 rounded-sketch-2 bg-surface-sunken px-4 py-3">
        {state.xml.trim() === '' ? (
          <p className="wd-text-body text-ink-muted">{t.empty}</p>
        ) : slow || !outcome ? (
          <p className="wd-text-body text-ink-muted">{t.checking}</p>
        ) : (
          <Report outcome={outcome} />
        )}
        <p className="wd-text-caption text-ink-muted">{t.engine}</p>
      </section>
    </div>
  );
}

