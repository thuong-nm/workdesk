import { COLORS, type Color } from '@/lib/api';
import { cn } from '@/lib/cn';
import { ROLE_DOT } from '@/lib/sketch';
import { S } from '@/lib/strings';

/** Palette-role swatches as a radio group (columns and types store roles, never colours). */
export function ColorPicker({ value, onChange, label }: { value: Color; onChange: (c: Color) => void; label: string }) {
  return (
    <div role="radiogroup" aria-label={label} className="flex flex-wrap gap-2">
      {COLORS.map((c) => (
        <button
          key={c}
          type="button"
          role="radio"
          aria-checked={value === c}
          aria-label={S.colors[c]}
          title={S.colors[c]}
          onClick={() => onChange(c)}
          className={cn(
            'size-6 rounded-blob border-thin border-ink',
            ROLE_DOT[c],
            value === c ? 'shadow-sketch-press outline outline-2 outline-offset-2 outline-ink' : 'hover:shadow-sketch-press',
          )}
        />
      ))}
    </div>
  );
}
