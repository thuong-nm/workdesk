// Shared markdown editor (task description, notes). Reads as "prose"; click or Enter switches to a textarea; blur
// saves. Links open in the system browser. Raw HTML is never rendered.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { MarkdownView } from './MarkdownView';

export interface MarkdownEditorProps {
  value: string;
  /** Called on blur when the text changed. */
  onSave: (value: string) => void;
  /** Called on every change while editing (autosave). */
  onChange?: (value: string) => void;
  /** Called whenever the textarea loses focus, changed or not (autosaving callers flush here). */
  onBlur?: () => void;
  /** Accessible name, e.g. "Description". */
  label: string;
  placeholder?: string;
  /** Line under the textarea while editing (default: "Markdown. Click outside to save."). */
  hint?: string;
  /**
   * `panel` (default): a field among others (task description). `page`: the whole page (a note) — prose-sized
   * textarea, and the caret lands where you clicked in the rendered text.
   */
  variant?: 'panel' | 'page';
  /** Reports edit mode, so callers can keep in-progress text when fresh data arrives. */
  onEditingChange?: (editing: boolean) => void;
  className?: string;
  id?: string;
}

/** The element that scrolls `el` (its height changes must not move the page). */
function scrollParent(el: HTMLElement): HTMLElement | null {
  for (let p = el.parentElement; p; p = p.parentElement) {
    const { overflowY } = getComputedStyle(p);
    if (overflowY === 'auto' || overflowY === 'scroll') return p;
  }
  return null;
}

/** Text position under the pointer (Chromium / WebKit and Firefox spellings). */
function caretAt(x: number, y: number): { node: Node; offset: number } | null {
  const doc = document as Document & {
    caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
    caretRangeFromPoint?: (x: number, y: number) => Range | null;
  };
  const pos = doc.caretPositionFromPoint?.(x, y);
  if (pos) return { node: pos.offsetNode, offset: pos.offset };
  const range = doc.caretRangeFromPoint?.(x, y);
  return range ? { node: range.startContainer, offset: range.startOffset } : null;
}

const BLOCK_MARKER = /^ {0,3}(?:(?:[-*+]|\d+[.)])[ \t]+(?:\[[ xX]\][ \t]+)?|#{1,6}[ \t]+|>[ \t]?)/;

/**
 * Where a click in the rendered markdown lands in the source: the clicked block's start (`data-md-start`, set by
 * MarkdownView), refined to the clicked word when the text around the pointer appears verbatim in that block.
 */
export function sourceOffsetFromClick(target: HTMLElement, x: number, y: number, source: string): number | null {
  const block = target.closest<HTMLElement>('[data-md-start]');
  if (!block) return null;
  const end = Number(block.dataset.mdEnd ?? source.length);
  let start = Number(block.dataset.mdStart);
  if (!Number.isFinite(start)) return null;
  // Past the block's marker ("- ", "1. ", "- [ ] ", "## ", "> "): the caret goes where the text starts.
  start += BLOCK_MARKER.exec(source.slice(start, end))?.[0].length ?? 0;
  const pos = caretAt(x, y);
  if (pos && pos.node.nodeType === Node.TEXT_NODE && block.contains(pos.node)) {
    const text = pos.node.textContent ?? '';
    const range = source.slice(start, end);
    for (const n of [12, 6, 3]) {
      const after = text.slice(pos.offset, pos.offset + n);
      if (after.length === n) {
        const i = range.indexOf(after);
        if (i >= 0) return start + i;
      }
      const before = text.slice(Math.max(0, pos.offset - n), pos.offset);
      if (before.length === n) {
        const i = range.indexOf(before);
        if (i >= 0) return start + i + n;
      }
    }
  }
  return start;
}

export function MarkdownEditor({ value, onSave, onChange, onBlur, label, placeholder, hint, variant = 'panel', onEditingChange, className, id }: MarkdownEditorProps) {
  const page = variant === 'page';
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(value);
  const area = useRef<HTMLTextAreaElement>(null);
  const viewRef = useRef<HTMLDivElement>(null);
  /** Caret for the next edit session. */
  const opening = useRef<number | null>(null);
  /** The textarea opens as tall as the text it replaces (no jump before it measures itself). */
  const [openHeight, setOpenHeight] = useState(0);
  const scroller = useRef<HTMLElement | null>(null);

  // Fresh data replaces the text only while not editing (keep in-progress edits).
  const [shown, setShown] = useState(value);
  if (!editing && shown !== value) {
    setShown(value);
    setDraft(value);
  }

  useEffect(() => {
    onEditingChange?.(editing);
  }, [editing, onEditingChange]);

  // Grow with the content without moving the page: shrinking to `auto` for a moment would clamp the scroll position
  // of a long note, so it is put back.
  const grow = () => {
    const el = area.current;
    if (!el) return;
    const sc = scroller.current;
    const top = sc?.scrollTop ?? 0;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight + 4}px`;
    if (sc && sc.scrollTop !== top) sc.scrollTop = top;
  };

  useLayoutEffect(() => {
    if (!editing || !area.current) return;
    const el = area.current;
    scroller.current = scrollParent(el);
    grow();
    const caret = Math.min(opening.current ?? el.value.length, el.value.length);
    opening.current = null;
    el.focus({ preventScroll: page });
    el.setSelectionRange(caret, caret);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per edit session
  }, [editing]);

  useLayoutEffect(() => {
    if (editing) grow();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- grow reads refs only
  }, [draft]);

  const start = (caret?: number) => {
    opening.current = caret ?? (page ? 0 : value.length);
    setOpenHeight(viewRef.current?.offsetHeight ?? 0);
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
          style={openHeight ? { height: openHeight } : undefined}
          onChange={(e) => {
            setDraft(e.target.value);
            onChange?.(e.target.value);
          }}
          onBlur={() => {
            // Switching to another window blurs too: save, but keep editing (focus comes back to the textarea).
            if (!document.hasFocus()) {
              if (draft !== value) onSave(draft);
            } else finish(false);
            onBlur?.();
          }}
          onKeyDown={onAreaKey}
          className={cn(
            'block w-full resize-none border border-field-line bg-surface text-ink focus:shadow-sketch',
            page ? 'wd-text-prose min-h-48 rounded-swash px-4 py-3' : 'wd-text-body min-h-24 rounded-sketch-2 p-3',
          )}
          spellCheck
        />
        <p className="wd-text-caption mt-1 text-ink-muted">{hint ?? S.editor.hint}</p>
      </div>
    );
  }

  const onViewClick = (e: MouseEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    // Clicking a link opens it; it doesn't start editing.
    if (target.closest('a')) return;
    start(page ? (sourceOffsetFromClick(target, e.clientX, e.clientY, value) ?? value.length) : undefined);
  };

  return (
    <div
      ref={viewRef}
      id={id}
      role="button"
      tabIndex={0}
      aria-label={S.editor.edit(label)}
      onClick={onViewClick}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && e.target === e.currentTarget) {
          e.preventDefault();
          start();
        }
      }}
      className={cn(
        'cursor-text hover:bg-surface-sunken',
        page ? 'min-h-48 rounded-swash border border-transparent px-4 py-3' : 'min-h-12 rounded-sketch-1 px-2 py-1h',
        className,
      )}
    >
      {value.trim() ? (
        <MarkdownView source={value} />
      ) : (
        <p className={cn(page ? 'wd-text-prose' : 'wd-text-body', 'text-ink-muted')}>{placeholder}</p>
      )}
    </div>
  );
}
