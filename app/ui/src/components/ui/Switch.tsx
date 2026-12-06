import { cn } from '@/lib/cn';

/** Hand-drawn on/off switch (role="switch"). */
export function Switch({ checked, onChange, label, disabled }: {
  checked: boolean;
  onChange: (value: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        'relative inline-flex h-6 w-12 shrink-0 items-center rounded-sketch-2 border-2 border-ink transition-colors',
        checked ? 'bg-highlight-green' : 'bg-surface',
      )}
    >
      <span
        aria-hidden
        className={cn(
          'absolute top-half size-4 rounded-blob border-thin border-ink transition-transform',
          checked ? 'translate-x-6 bg-primary' : 'translate-x-half bg-surface',
        )}
      />
    </button>
  );
}
