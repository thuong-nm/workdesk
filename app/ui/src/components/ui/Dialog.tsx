import { useEffect, useId, useRef, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { Icon } from '@/components/sketch/Icon';

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/**
 * Keeps Tab inside `container`, closes on Escape, and gives focus back to whatever had it when it opened.
 * Escape is handled on the container, so the innermost open layer closes first.
 */
export function useFocusTrap(container: React.RefObject<HTMLElement | null>, onEscape: () => void, autoFocus = true) {
  const escape = useRef(onEscape);
  useEffect(() => {
    escape.current = onEscape;
  });
  useEffect(() => {
    const el = container.current;
    if (!el) return;
    const previous = document.activeElement as HTMLElement | null;
    if (autoFocus && !el.contains(document.activeElement)) {
      const first = el.querySelector<HTMLElement>('[data-autofocus]') ?? el.querySelector<HTMLElement>(FOCUSABLE);
      (first ?? el).focus();
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        escape.current();
        return;
      }
      if (e.key !== 'Tab') return;
      const items = Array.from(el.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((n) => n.offsetParent !== null || n === document.activeElement);
      if (items.length === 0) return;
      const first = items[0];
      const last = items[items.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    };
    el.addEventListener('keydown', onKey);
    return () => {
      el.removeEventListener('keydown', onKey);
      if (previous && document.contains(previous)) previous.focus();
    };
  }, [container, autoFocus]);
}

/** Modal dialog: scrim, hand-drawn card, title, Escape closes, focus trapped. */
export function Dialog({ title, onClose, children, footer, className, wide }: {
  title: ReactNode;
  onClose: () => void;
  children?: ReactNode;
  footer?: ReactNode;
  className?: string;
  /** Prose width (DESIGN.md → prose) instead of the dialog's, for reading or writing a longer text. */
  wide?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const titleId = useId();
  useFocusTrap(ref, onClose);
  return createPortal(
    <div className="fixed inset-0 z-50 flex items-start justify-center overflow-y-auto bg-scrim p-6 pt-24" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        className={cn('sketchy shadow-float w-full rounded-sketch-2 bg-surface p-5 text-ink', wide ? 'max-w-prose' : 'max-w-dialog', className)}
      >
        <div className="mb-3 flex items-start justify-between gap-3">
          <h2 id={titleId} className="wd-text-section-title">
            {title}
          </h2>
          <button type="button" className="btn-quiet -mr-2 -mt-1" aria-label={S.common.close} onClick={onClose}>
            <Icon name="close" />
          </button>
        </div>
        {children}
        {footer && <div className="mt-5 flex justify-end gap-3">{footer}</div>}
      </div>
    </div>,
    document.body,
  );
}
