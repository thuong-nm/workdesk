import { useState } from 'react';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';

/** Monospace snippet with a Copy button. */
export function CopyBlock({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      toast({ title: S.common.copyFailed, description: S.common.copyFailedDetail, variant: 'error' });
    }
  };
  return (
    <div className="flex items-start gap-2">
      <pre aria-label={label} className="wd-text-code min-w-0 flex-1 overflow-x-auto whitespace-pre-wrap break-all rounded-swash bg-surface-sunken p-3 text-ink">
        {text}
      </pre>
      <Button size="sm" onClick={() => void copy()} aria-label={`${S.common.copy}: ${label}`}>
        <Icon name={copied ? 'check' : 'copy'} className="size-4" />
        {copied ? S.common.copied : S.common.copy}
      </Button>
    </div>
  );
}
