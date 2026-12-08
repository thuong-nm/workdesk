import type { ReactNode } from 'react';
import { cn } from '@/lib/cn';
import { Select, TextInput } from '@/components/ui/Field';
import { Switch } from '@/components/ui/Switch';
import { ViewTab } from '@/components/ui/ViewTab';

/** A tool's row of options, under its description: they wrap on a narrow window. */
export function OptionBar({ children, className }: { children: ReactNode; className?: string }) {
  return <div className={cn('flex flex-wrap items-center gap-x-6 gap-y-2', className)}>{children}</div>;
}

/** An option's name as a pencil note, then its control. */
function Labelled({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-2">
      <span aria-hidden className="wd-text-pencil-note text-ink-muted">
        {label}
      </span>
      {children}
    </div>
  );
}

export interface ChoiceOption<T extends string> {
  value: T;
  label: string;
}

/** One of a few values, as tabs (the chosen one on a swash). */
export function Choice<T extends string>({ label, value, options, onChange }: {
  label: string;
  value: T;
  options: readonly ChoiceOption<T>[];
  onChange: (value: T) => void;
}) {
  return (
    <div role="group" aria-label={label} className="flex flex-wrap items-center gap-1">
      <span aria-hidden className="wd-text-pencil-note mr-1 text-ink-muted">
        {label}
      </span>
      {options.map((o) => (
        <ViewTab key={o.value} active={o.value === value} onClick={() => onChange(o.value)}>
          {o.label}
        </ViewTab>
      ))}
    </div>
  );
}

/** One of many values, in the ruled-line select. */
export function SelectOption<T extends string>({ label, value, options, onChange, className = 'w-40' }: {
  label: string;
  value: T;
  options: readonly ChoiceOption<T>[];
  onChange: (value: T) => void;
  className?: string;
}) {
  return (
    <Labelled label={label}>
      <Select aria-label={label} value={value} onChange={(e) => onChange(e.target.value as T)} className={className}>
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </Select>
    </Labelled>
  );
}

/** On / off, with its name beside the switch. */
export function Toggle({ label, checked, onChange }: { label: string; checked: boolean; onChange: (value: boolean) => void }) {
  return (
    <div className="flex items-center gap-2">
      <Switch label={label} checked={checked} onChange={onChange} />
      <span aria-hidden className="wd-text-body cursor-pointer text-ink" onClick={() => onChange(!checked)}>
        {label}
      </span>
    </div>
  );
}

/** A whole number between `min` and `max`; what is typed outside them is brought back inside when it is used. */
export function NumberOption({ label, value, min, max, onChange, className = 'w-16' }: {
  label: string;
  value: number;
  min: number;
  max: number;
  onChange: (value: number) => void;
  className?: string;
}) {
  return (
    <Labelled label={label}>
      <TextInput
        type="number"
        inputMode="numeric"
        aria-label={label}
        min={min}
        max={max}
        value={Number.isFinite(value) ? value : ''}
        onChange={(e) => {
          const n = Math.round(Number(e.target.value));
          if (e.target.value !== '' && Number.isFinite(n)) onChange(n);
        }}
        onBlur={() => onChange(Math.min(max, Math.max(min, value)))}
        className={className}
      />
    </Labelled>
  );
}

/** Input and output side by side on a wide window, one under the other on a narrow one. */
export function Panes({ children, className }: { children: ReactNode; className?: string }) {
  return <div className={cn('grid gap-4 xl:grid-cols-2', className)}>{children}</div>;
}

/** Clamps `n` into `[min, max]` (NaN → `min`): for numbers a tool reads from an option. */
export const clamp = (n: number, min: number, max: number) => (Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : min);
