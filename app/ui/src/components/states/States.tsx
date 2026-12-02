import type { ReactNode } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { Illustration, type IllustrationName } from '@/components/sketch/Illustration';
import { Button } from '@/components/ui/Button';

/** Hand-drawn picture + one handwritten sentence + optional detail + one action (DESIGN.md → Components). */
export function StateMessage({ picture, title, detail, action, className, role }: {
  picture: IllustrationName;
  title: ReactNode;
  detail?: ReactNode;
  action?: ReactNode;
  className?: string;
  role?: 'status' | 'alert';
}) {
  return (
    <div role={role} className={cn('mx-auto flex max-w-dialog flex-col items-center gap-3 px-6 py-10 text-center', className)}>
      <Illustration name={picture} />
      <p className="wd-text-section-title text-ink">{title}</p>
      {detail && <p className="wd-text-body text-ink-muted">{detail}</p>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export function LoadingState({ title = S.common.loading, className }: { title?: string; className?: string }) {
  return <StateMessage picture="spiral" title={title} role="status" className={className} />;
}

export function ErrorState({ title, error, onRetry, className }: { title: string; error: string | null; onRetry?: () => void; className?: string }) {
  return (
    <StateMessage
      picture="error"
      role="alert"
      title={title}
      detail={error}
      className={className}
      action={onRetry && <Button onClick={onRetry}>{S.common.retry}</Button>}
    />
  );
}
