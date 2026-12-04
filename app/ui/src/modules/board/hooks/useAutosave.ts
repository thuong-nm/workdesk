import { useCallback, useEffect, useRef } from 'react';

/**
 * Saves a text a moment after the last change while it is being typed, like a note (DECISIONS D108): `change` on every
 * keystroke, `flush` to save what is pending at once (leaving the field). What is pending is saved when the component
 * goes away too, so closing the panel or the dialog keeps it. `save` is only called with a text that differs from
 * `current`.
 */
export function useAutosave(current: string, save: (text: string) => void, delay = 800) {
  const pending = useRef<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const latest = useRef({ current, save });
  useEffect(() => {
    latest.current = { current, save };
  });

  const flush = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    const text = pending.current;
    pending.current = null;
    if (text !== null && text !== latest.current.current) latest.current.save(text);
  }, []);

  const change = useCallback(
    (text: string) => {
      pending.current = text;
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(flush, delay);
    },
    [flush, delay],
  );

  /** Saves `text` now (the editor's own save on leaving it), dropping what was pending. */
  const saveNow = useCallback(
    (text: string) => {
      pending.current = text;
      flush();
    },
    [flush],
  );

  useEffect(() => flush, [flush]);
  return { change, flush, saveNow };
}
