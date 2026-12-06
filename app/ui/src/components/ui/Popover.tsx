import { useEffect, useRef, type ReactNode } from 'react';
import { cn } from '@/lib/cn';
import { useFocusTrap } from './Dialog';

/** Small anchored menu card. Closes on Escape and outside click; focus returns to the trigger. */
export function Popover({ onClose, children, className, label }: { onClose: () => void; children: ReactNode; className?: string; label: string }) {
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, onClose);
  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    document.addEventListener('mousedown', onDown);
    return () => document.removeEventListener('mousedown', onDown);
  }, [onClose]);
  return (
    <div ref={ref} role="dialog" aria-label={label} className={cn('sketchy shadow-float absolute z-40 rounded-sketch-3 bg-surface p-3 text-ink', className)}>
      {children}
    </div>
  );
}
