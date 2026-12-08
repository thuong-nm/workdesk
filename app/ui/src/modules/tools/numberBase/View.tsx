import { useDeferredValue, useMemo } from 'react';
import { S } from '@/lib/strings';
import { Choice, clamp, NumberOption, OptionBar, Toggle } from '../components/Options';
import { TextPane } from '../components/TextPane';
import { position } from '../lib/text';
import { useToolState, type ToolChoices } from '../store';
import { ResultList, type ResultRow } from '../components/ResultList';
import { bitLength, digitRange, fixedWidth, formatInBase, parseInteger, patternIn, type WriteOptions } from './logic';

type InputBase = '2' | '8' | '10' | '16' | 'other';
type Width = '8' | '16' | '32' | '64';

const DEFAULTS = { input: '', base: '10' as InputBase, other: 36, upper: true, group: false, width: '32' as Width };
const PERSIST = ['base', 'other', 'upper', 'group', 'width'] as const;
const BASES: readonly InputBase[] = ['2', '8', '10', '16', 'other'];
const WIDTHS: readonly Width[] = ['8', '16', '32', '64'];
const CHOICES: ToolChoices<typeof DEFAULTS> = { base: BASES, width: WIDTHS };

const SAMPLES: Record<Exclude<InputBase, 'other'>, string> = { '2': '1101 1110 1010 1101', '8': '755', '10': '-42', '16': 'DEAD_BEEF' };

/** Number Base: a whole number of any size read in one base and written in the others, with its two's complement. */
export default function NumberBaseTool() {
  const t = S.tool.numberBase;
  const [state, patch] = useToolState('numberBase', DEFAULTS, PERSIST, CHOICES);
  const input = useDeferredValue(state.input);
  // A remembered choice counts only while it is still one.
  const inputBase = state.base;
  const widthChoice = state.width;
  const other = clamp(state.other, 2, 36);
  const base = inputBase === 'other' ? other : Number(inputBase);
  const options: WriteOptions = { upper: state.upper, group: state.group };
  const width = Number(widthChoice);

  const parsed = useMemo(() => parseInteger(input, base), [input, base]);
  const value = parsed?.ok ? parsed.value : null;

  const rows = useMemo((): ResultRow[] | null => {
    if (value === null) return null;
    const write = (b: number) => formatInBase(value, b, { upper: state.upper, group: state.group });
    return [
      { label: t.binary, value: write(2), note: value >= 0n ? t.bits(bitLength(value)) : undefined },
      { label: t.octal, value: write(8) },
      { label: t.decimal, value: write(10) },
      { label: t.hex, value: write(16) },
      { label: t.baseN(other), value: write(other) },
    ];
  }, [t, value, other, state.upper, state.group]);

  const fixed = value === null ? null : fixedWidth(value, width);

  let error: string | undefined;
  let hint: string = t.hint;
  if (parsed && !parsed.ok) {
    const e = parsed.error;
    if (e.code === 'badDigit') {
      const { line, column } = position(input, e.index);
      error = S.tools.errorAt(line, column, t.errors.badDigit(e.char, e.base, digitRange(e.base)));
    } else error = t.errors.noDigits;
  } else if (parsed?.ok && parsed.prefix && parsed.base !== base) hint = t.readAs(parsed.base, parsed.prefix);

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={t.inputBase}
          value={inputBase}
          options={[
            { value: '2', label: t.binary },
            { value: '8', label: t.octal },
            { value: '10', label: t.decimal },
            { value: '16', label: t.hex },
            { value: 'other', label: t.other },
          ]}
          onChange={(b) => patch({ base: b })}
        />
        <NumberOption label={t.otherBase} value={state.other} min={2} max={36} onChange={(n) => patch({ other: n })} />
        <Toggle label={t.group} checked={state.group} onChange={(group) => patch({ group })} />
        <Toggle label={t.upper} checked={state.upper} onChange={(upper) => patch({ upper })} />
      </OptionBar>
      <TextPane
        label={S.tools.input}
        value={state.input}
        onChange={(text) => patch({ input: text })}
        placeholder={t.placeholder}
        sample={inputBase === 'other' ? (123456789n).toString(other) : SAMPLES[inputBase]}
        rows={3}
        className="max-w-prose"
        error={error}
        hint={hint}
      />
      {rows && <ResultList rows={rows} label={t.results} />}
      {fixed && (
        <section aria-label={t.twos} className="flex flex-col gap-2">
          <OptionBar>
            <h3 className="wd-text-body-strong text-ink">{t.twos}</h3>
            <Choice
              label={t.width}
              value={widthChoice}
              options={WIDTHS.map((w) => ({ value: w, label: w }))}
              onChange={(w) => patch({ width: w })}
            />
          </OptionBar>
          {fixed.ok ? (
            <ResultList
              label={t.twos}
              rows={[
                { label: t.binary, value: patternIn(fixed.pattern, width, 2, options) },
                { label: t.hex, value: patternIn(fixed.pattern, width, 16, options) },
                { label: t.signed, value: formatInBase(fixed.signed, 10, options) },
                { label: t.unsigned, value: formatInBase(fixed.unsigned, 10, options) },
              ]}
            />
          ) : (
            <p className="wd-text-caption max-w-prose text-ink-muted">
              {t.doesNotFit(width, String(fixed.min), String(fixed.maxSigned), String(fixed.max))}
            </p>
          )}
        </section>
      )}
    </div>
  );
}
