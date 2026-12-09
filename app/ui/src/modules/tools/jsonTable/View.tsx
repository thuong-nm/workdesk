import { useDeferredValue, useMemo } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { Choice, OptionBar, Panes, Toggle } from '../components/Options';
import { PaneButton, TextPane } from '../components/TextPane';
import { parseJson } from '../jsonFormat/logic';
import { jsonErrorText } from '../jsonFormat/errors';
import { utf8Encode } from '../lib/bytes';
import { saveFile } from '../lib/files';
import { useToolState, type ToolChoices } from '../store';
import { cellKind, cellText, toCsv, toTable, UTF8_BOM, type Delimiter, type Table } from './logic';

const DEFAULTS = { input: '', flatten: true, delimiter: 'comma' as Delimiter, header: true, bom: true };
const PERSIST = ['flatten', 'delimiter', 'header', 'bom'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { delimiter: ['comma', 'semicolon', 'tab'] };

/** The table shows this many rows at most; the CSV has them all. */
const MAX_ROWS = 500;

const SAMPLE = `[
  {"id": 1, "name": "Nguyễn Văn An", "email": "an@example.com", "address": {"city": "Hà Nội", "zip": "100000"}, "tags": ["admin", "dev"], "active": true},
  {"id": 2, "name": "Trần Thị Bình", "email": "binh@example.com", "address": {"city": "Đà Nẵng", "zip": "550000"}, "tags": [], "active": false},
  {"id": 12345678901234567890, "name": "Lê \\"Cường\\", Jr.", "address": {"city": "Huế"}, "note": null, "active": true}
]`;

/** The first rows as an HTML table; a column whose values are all numbers is aligned right. */
function TablePreview({ table }: { table: Table }) {
  const t = S.tool.jsonTable;
  const { columns, rows } = table;
  const shown = useMemo(() => rows.slice(0, MAX_ROWS), [rows]);
  const numeric = useMemo(
    () =>
      columns.map((_, i) => {
        let any = false;
        for (const row of shown) {
          const kind = cellKind(row[i]);
          if (kind === 'empty') continue;
          if (kind !== 'number') return false;
          any = true;
        }
        return any;
      }),
    [columns, shown],
  );

  return (
    <div className="flex min-w-0 flex-col">
      <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
        <h3 className="field-label mb-0">{t.table}</h3>
        <span className="wd-text-pencil-note text-ink-muted">{t.size(rows.length, columns.length)}</span>
      </div>
      {rows.length === 0 || columns.length === 0 ? (
        <p className="wd-text-body text-ink-muted">{rows.length === 0 ? t.emptyArray : t.noColumns}</p>
      ) : (
        <>
          <div className="max-h-prose overflow-auto rounded-swash border border-field-line bg-surface">
            <table className="wd-text-body w-full border-separate border-spacing-0 text-ink">
              <thead>
                <tr>
                  {columns.map((name, i) => (
                    <th
                      key={i}
                      scope="col"
                      className={cn(
                        'wd-text-label sticky top-0 whitespace-nowrap border-b-thin border-ink-muted bg-surface px-3 py-1h font-normal text-ink-muted',
                        numeric[i] ? 'text-right' : 'text-left',
                      )}
                    >
                      {name}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {shown.map((row, r) => (
                  <tr key={r}>
                    {columns.map((_, i) => {
                      const text = cellText(row[i]);
                      return (
                        <td
                          key={i}
                          className={cn('px-3 py-1 align-top', r < shown.length - 1 && 'border-b-thin border-ink-faint', numeric[i] && 'text-right tabular-nums')}
                        >
                          <div title={text.length > 32 ? text : undefined} className={cn('max-w-72 truncate', cellKind(row[i]) === 'json' && 'wd-text-code')}>
                            {text}
                          </div>
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {rows.length > MAX_ROWS && <p className="wd-text-caption mt-1 text-ink-muted">{t.showing(MAX_ROWS, rows.length)}</p>}
        </>
      )}
    </div>
  );
}

/** JSON Array to Table, CSV: the rows as a table, and as CSV / TSV to copy or save (with a BOM for Excel). */
export default function JsonTableTool() {
  const t = S.tool.jsonTable;
  const [state, patch] = useToolState('jsonTable', DEFAULTS, PERSIST, CHOICES);
  const delimiter: Delimiter = state.delimiter === 'semicolon' || state.delimiter === 'tab' ? state.delimiter : 'comma';
  const input = useDeferredValue(state.input);
  const result = useMemo(() => {
    if (!input.trim()) return null;
    const parsed = parseJson(input);
    if (!parsed.ok) return { jsonError: parsed.error } as const;
    return toTable(parsed.value, state.flatten);
  }, [input, state.flatten]);
  const table = result && 'ok' in result && result.ok ? result.table : null;
  const csv = useMemo(() => (table ? toCsv(table, { delimiter, header: state.header }) : ''), [table, delimiter, state.header]);
  const error = !result ? undefined : 'jsonError' in result ? jsonErrorText(result.jsonError) : result.ok ? undefined : t.errors.notTable;
  const tsv = delimiter === 'tab';

  const save = () => {
    if (!table) return;
    // A file gets RFC 4180's CR LF between records; the BOM, when on, goes before the text.
    const bytes = utf8Encode(toCsv(table, { delimiter, header: state.header, newline: '\r\n' }));
    let content = bytes;
    if (state.bom) {
      content = new Uint8Array(UTF8_BOM.length + bytes.length);
      content.set(UTF8_BOM);
      content.set(bytes, UTF8_BOM.length);
    }
    void saveFile(tsv ? 'table.tsv' : 'table.csv', content, [tsv ? { name: 'TSV', extensions: ['tsv', 'txt'] } : { name: 'CSV', extensions: ['csv'] }]);
  };

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Toggle label={t.flatten} checked={state.flatten} onChange={(flatten) => patch({ flatten })} />
        <Choice
          label={t.delimiter}
          value={delimiter}
          options={[
            { value: 'comma', label: t.comma },
            { value: 'semicolon', label: t.semicolon },
            { value: 'tab', label: t.tab },
          ]}
          onChange={(value) => patch({ delimiter: value })}
        />
        <Toggle label={t.header} checked={state.header} onChange={(header) => patch({ header })} />
        <Toggle label={t.bom} checked={state.bom} onChange={(bom) => patch({ bom })} />
      </OptionBar>
      <Panes>
        <TextPane
          label={S.tools.input}
          value={state.input}
          onChange={(text) => patch({ input: text })}
          placeholder={t.placeholder}
          sample={SAMPLE}
          wrap={false}
          error={error}
        />
        <TextPane
          label={tsv ? 'TSV' : 'CSV'}
          value={csv}
          wrap={false}
          hint={csv ? (state.bom ? t.bomOn : t.bomOff) : undefined}
          actions={
            <PaneButton disabled={!csv} onClick={save}>
              {S.tools.save}
            </PaneButton>
          }
        />
      </Panes>
      {table && <TablePreview table={table} />}
    </div>
  );
}
