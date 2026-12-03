import { useEffect } from 'react';
import { isTypingTarget } from '@/lib/sketch';
import { useNotes } from '../store';

/** `N` (not while typing, no modifiers, no dialog open) creates a note — like `C` on the board. */
export function useNewNoteShortcut() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== 'n' || e.ctrlKey || e.metaKey || e.altKey || e.repeat) return;
      if (isTypingTarget(e.target) || document.querySelector('[aria-modal="true"]')) return;
      const { status, view } = useNotes.getState();
      if (status !== 'ready' || view !== 'notes') return;
      e.preventDefault();
      void useNotes.getState().createNote();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, []);
}
