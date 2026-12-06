import { useToasts } from '@/stores/toasts';
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { Icon } from '@/components/sketch/Icon';
import { StatusDot } from './Marks';

/**
 * Bottom-right stack of hand-drawn notes. Errors are announced assertively. `data-layer`: a floating layer, so pressing
 * a toast (its Undo, its ×) doesn't count as a press outside the task panel.
 */
export function Toaster() {
  const toasts = useToasts((s) => s.toasts);
  const dismiss = useToasts((s) => s.dismiss);
  return (
    <div data-layer className="pointer-events-none fixed bottom-4 right-4 z-50 flex w-dialog max-w-full flex-col gap-3">
      {toasts.map((t, i) => (
        <div
          key={t.id}
          role={t.variant === 'error' ? 'alert' : 'status'}
          className={cn('sketchy shadow-float slide-in-right pointer-events-auto flex items-start gap-3 bg-surface p-3', i % 2 ? 'rounded-sketch-2' : 'rounded-sketch-1')}
        >
          {t.variant === 'error' && <StatusDot color="red" className="mt-1h" />}
          <div className="min-w-0 flex-1">
            <p className={cn('wd-text-body-strong', t.variant === 'error' ? 'text-danger' : 'text-ink')}>{t.title}</p>
            {t.description && <p className="wd-text-body text-ink-muted">{t.description}</p>}
          </div>
          {t.action && (
            <button
              type="button"
              className="btn btn-secondary btn-sm pressable"
              onClick={() => {
                t.action!.onClick();
                dismiss(t.id);
              }}
            >
              {t.action.label}
            </button>
          )}
          <button type="button" className="btn-quiet -mr-1 -mt-1" aria-label={S.common.dismiss} onClick={() => dismiss(t.id)}>
            <Icon name="close" className="size-4" />
          </button>
        </div>
      ))}
    </div>
  );
}
