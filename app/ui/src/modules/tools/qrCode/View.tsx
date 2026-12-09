import { S } from '@/lib/strings';
import { Choice, NumberOption, OptionBar } from '../components/Options';
import { useToolState } from '../store';
import { LEVELS, MARGIN, RECOVERY, SIZE } from './logic';
import { MakePane } from './MakePane';
import { ReadPane } from './ReadPane';
import { CHOICES, DEFAULTS, PERSIST } from './state';

/**
 * QR Code: makes a code from text (error correction level, PNG size, margin), to save as PNG or SVG or copy; and reads
 * the code in an image opened, dropped or pasted, saying what it holds (a link, a Wi-Fi network, a contact…).
 */
export default function QrCodeTool() {
  const t = S.tool.qrCode;
  const [state, patch] = useToolState('qrCode', DEFAULTS, PERSIST, CHOICES);
  const making = state.mode === 'make';
  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={S.tools.mode}
          value={state.mode}
          options={[
            { value: 'make', label: t.make },
            { value: 'read', label: t.read },
          ]}
          onChange={(mode) => patch({ mode })}
        />
        {making && (
          <>
            <Choice
              label={t.level}
              value={state.level}
              options={LEVELS.map((level) => ({ value: level, label: t.levelOption(level, RECOVERY[level]) }))}
              onChange={(level) => patch({ level })}
            />
            <NumberOption label={t.size} value={state.size} min={SIZE.min} max={SIZE.max} onChange={(size) => patch({ size })} className="w-24" />
            <NumberOption label={t.margin} value={state.margin} min={MARGIN.min} max={MARGIN.max} onChange={(margin) => patch({ margin })} />
          </>
        )}
      </OptionBar>
      {making ? <MakePane state={state} patch={patch} /> : <ReadPane state={state} patch={patch} />}
    </div>
  );
}
