// Shared markdown editor (task description today, Notes later). Reads as "prose"; click or Enter switches to a
// textarea; blur saves. Links open in the system browser. Raw HTML is never rendered.
import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { MarkdownView } from './MarkdownView';

export interface MarkdownEditorProps {
  value: string;
  /** Called on blur when the text changed. */
  onSave: (value: string) => void;
  /** Accessible name, e.g. "Description". */
  label: string;
  placeholder?: string;
  /** Reports edit mode, so callers can keep in-progress text when fresh data arrives. */
  onEditingChange?: (editing: boolean) => void;
  className?: string;
  id?: string;
}

export function MarkdownEditor({ value, onSave, label, placeholder, onEditingChange, className, id }: MarkdownEditorProps) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(value);
  const area = useRef<HTMLTextAreaElement>(null);
  const viewRef = useRef<HTMLDivElement>(null);

  // Fresh data replaces the text only while not editing (keep in-progress edits).
  const [shown, setShown] = useState(value);
  if (!editing && shown !== value) {
    setShown(value);
    setDraft(value);
  }

  useEffect(() => {
    onEditingChange?.(editing);
  }, [editing, onEditingChange]);

  useEffect(() => {
    if (!editing || !area.current) return;
    const el = area.current;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, [editing]);

  // Grow with the content.
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight + 4}px`;
  }, [draft, editing]);

  const start = () => {
    setDraft(value);
    setEditing(true);
  };
  const finish = (refocus: boolean) => {
    setEditing(false);
    if (draft !== value) onSave(draft);
    if (refocus) requestAnimationFrame(() => viewRef.current?.focus());
  };

  const onAreaKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Escape' || (e.key === 'Enter' && (e.metaKey || e.ctrlKey))) {
      // First Escape ends editing (and saves); it must not also close the panel around us.
      e.preventDefault();
      e.stopPropagation();
      e.nativeEvent.stopImmediatePropagation();
      finish(true);
    }
  };

  if (editing) {
    return (
      <div className={className}>
        <textarea
          ref={area}
          id={id}
          aria-label={label}
          value={draft}
          placeholder={placeholder}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={() => finish(false)}
          onKeyDown={onAreaKey}
          className="wd-text-body block min-h-24 w-full resize-none rounded-sketch-2 border-2 border-ink bg-surface p-3 text-ink focus:shadow-sketch"
          spellCheck
        />
        <p className="wd-text-caption mt-1 text-ink-muted">{S.editor.hint}</p>
      </div>
    );
  }

  return (
    <div
      ref={viewRef}
      id={id}
      role="button"
      tabIndex={0}
      aria-label={S.editor.edit(label)}
      onClick={(e) => {
        // Clicking a link opens it; it doesn't start editing.
        if ((e.target as HTMLElement).closest('a')) return;
        start();
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && e.target === e.currentTarget) {
          e.preventDefault();
          start();
        }
      }}
      className={cn('min-h-12 cursor-text rounded-sketch-1 px-2 py-1h hover:bg-surface-sunken', className)}
    >
      {value.trim() ? <MarkdownView source={value} /> : <p className="wd-text-body text-ink-muted">{placeholder}</p>}
    </div>
  );
}
