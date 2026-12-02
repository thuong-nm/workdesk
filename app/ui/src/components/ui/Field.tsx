import { forwardRef, useId, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from 'react';
import { cn } from '@/lib/cn';
import { Icon } from '@/components/sketch/Icon';

/** Label + control + optional hint / error, stacked. */
export function FieldRow({ label, htmlFor, hint, error, children, className }: {
  label: ReactNode;
  htmlFor?: string;
  hint?: ReactNode;
  error?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn('flex flex-col', className)}>
      <label htmlFor={htmlFor} className="field-label">
        {label}
      </label>
      {children}
      {error ? (
        <p role="alert" className="wd-text-caption mt-1 text-danger">
          {error}
        </p>
      ) : hint ? (
        <p className="wd-text-caption mt-1 text-ink-muted">{hint}</p>
      ) : null}
    </div>
  );
}

/** Ruled-line text input (underline only; yellow highlighter on focus). */
export const TextInput = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement> & { strong?: boolean }>(
  function TextInput({ className, strong, ...rest }, ref) {
    return <input ref={ref} className={cn('field', strong && 'field-title', className)} {...rest} />;
  },
);

/** Native select in the ruled-line style with a hand-drawn chevron. */
export const Select = forwardRef<HTMLSelectElement, SelectHTMLAttributes<HTMLSelectElement>>(function Select(
  { className, children, ...rest },
  ref,
) {
  return (
    <div className={cn('relative', className)}>
      <select ref={ref} className="field" {...rest}>
        {children}
      </select>
      <Icon name="chevron" className="pointer-events-none absolute right-1 top-2 size-4 text-ink" />
    </div>
  );
});

export function useFieldId(prefix: string) {
  return `${prefix}-${useId()}`;
}
