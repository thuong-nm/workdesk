import { forwardRef, type ButtonHTMLAttributes } from 'react';
import { cn } from '@/lib/cn';

type Variant = 'primary' | 'secondary' | 'danger' | 'quiet';

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  /** primary: ink fill — only ONE per screen (DESIGN.md → Components). */
  variant?: Variant;
  size?: 'md' | 'sm';
}

const VARIANT: Record<Variant, string> = {
  primary: 'btn pressable btn-primary',
  secondary: 'btn pressable btn-secondary',
  danger: 'btn pressable btn-danger',
  quiet: 'btn-quiet',
};

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = 'secondary', size = 'md', className, type = 'button', ...rest },
  ref,
) {
  return <button ref={ref} type={type} className={cn(VARIANT[variant], size === 'sm' && variant !== 'quiet' && 'btn-sm', className)} {...rest} />;
});
