import { useId, useState, type ReactNode } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { copyText, pasteText } from '../lib/files';
import { lineCount } from '../lib/text';

/** The quiet "Copy" button: copies `text` and says "Copied" for a moment. */
export function CopyButton({ text, label = S.tools.copy, disabled }: { text: string; label?: string; disabled?: boolean }) {
  const [copied, setCopied] = useState(false);
  return (
    <Button
      variant="quiet"
      className="wd-text-label px-2"
      disabled={disabled ?? !text}
      onClick={() =>
        void copyText(text).then((ok) => {
          if (!ok) return;
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        })
      }
    >
      <Icon name={copied ? 'check' : 'copy'} className="size-4" />
      {copied ? S.tools.copied : label}
    </Button>
  );
}

/** A quiet icon button for a pane's label row: its name is the tooltip and what a screen reader says. */
export function IconPaneButton({ icon, label, ...rest }: { icon: IconName; label: string } & Omit<Parameters<typeof Button>[0], 'children'>) {
  return (
    <Button variant="quiet" aria-label={label} title={label} {...rest}>
      <Icon name={icon} className="size-4" />
    </Button>
  );
}

/** A copy button as an icon (a tick for a moment once copied): for a value in a table row. */
export function CopyIconButton({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <IconPaneButton
      icon={copied ? 'check' : 'copy'}
      label={copied ? S.tools.copied : label}
      onClick={() =>
        void copyText(text).then((ok) => {
          if (!ok) return;
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        })
      }
    />
  );
}

/** A quiet text button for a pane's label row. */
export function PaneButton({ children, ...rest }: Parameters<typeof Button>[0]) {
  return (
    <Button variant="quiet" className="wd-text-label px-2" {...rest}>
      {children}
    </Button>
  );
}

export interface TextPaneProps {
  label: string;
  value: string;
  /** Typing changes it. Without it the pane is a read-only output with a Copy button. */
  onChange?: (value: string) => void;
  placeholder?: string;
  /** What "Example" fills in; no Example button without it. */
  sample?: string;
  /** Under the text, in `danger` (a string, or what the tool wants to show). */
  error?: ReactNode;
  /** Under the text in `ink-muted`, when there is no error. */
  hint?: ReactNode;
  /** More buttons on the label row, before the pane's own. */
  actions?: ReactNode;
  rows?: number;
  /** Long lines wrap (default); off for code, which then scrolls sideways. */
  wrap?: boolean;
  /** Monospace (default) or the body font. */
  mono?: boolean;
  className?: string;
}

/**
 * A labelled text box for a tool: an input (Paste, Example, Clear) or a read-only output (Copy), with its size in
 * characters and lines. Spell checking is off: the text is code or data.
 */
export function TextPane({ label, value, onChange, placeholder, sample, error, hint, actions, rows = 12, wrap = true, mono = true, className }: TextPaneProps) {
  const id = useId();
  const readOnly = !onChange;
  return (
    <div className={cn('flex min-w-0 flex-col', className)}>
      <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
        <label htmlFor={id} className="field-label mb-0">
          {label}
        </label>
        {value && <span className="wd-text-pencil-note text-ink-muted">{S.tools.counts(value.length, lineCount(value))}</span>}
        <div className="ml-auto flex flex-wrap items-center">
          {actions}
          {onChange && (
            <>
              <PaneButton onClick={() => void pasteText().then((text) => text !== null && onChange(text))}>{S.tools.paste}</PaneButton>
              {sample !== undefined && <PaneButton onClick={() => onChange(sample)}>{S.tools.sample}</PaneButton>}
              <PaneButton disabled={!value} onClick={() => onChange('')}>
                {S.tools.clear}
              </PaneButton>
            </>
          )}
          {readOnly && <CopyButton text={value} />}
        </div>
      </div>
      <textarea
        id={id}
        value={value}
        readOnly={readOnly}
        placeholder={placeholder}
        rows={rows}
        wrap={wrap ? 'soft' : 'off'}
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        aria-invalid={error ? true : undefined}
        onChange={onChange && ((e) => onChange(e.target.value))}
        className={cn(
          'block w-full resize-y rounded-swash border p-3 text-ink focus:shadow-sketch',
          mono ? 'wd-text-code' : 'wd-text-body',
          error ? 'border-danger' : 'border-field-line',
          readOnly ? 'bg-surface-sunken' : 'bg-surface',
          !wrap && 'overflow-x-auto whitespace-pre',
        )}
      />
      {error ? (
        <p role="alert" className="wd-text-caption mt-1 whitespace-pre-wrap text-danger">
          {error}
        </p>
      ) : hint ? (
        <p className="wd-text-caption mt-1 text-ink-muted">{hint}</p>
      ) : null}
    </div>
  );
}
