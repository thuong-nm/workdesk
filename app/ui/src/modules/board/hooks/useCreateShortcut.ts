import { useEffect } from 'react';
import { isTypingTarget } from '@/lib/sketch';
import { useBoard } from '../store';

/** `C` (not while typing, no modifiers, no dialog open) opens the quick-create form. */
export function useCreateShortcut() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== 'c' || e.ctrlKey || e.metaKey || e.altKey || e.repeat) return;
      if (isTypingTarget(e.target) || document.querySelector('[aria-modal="true"]')) return;
      const { status, view, creating } = useBoard.getState();
      if (status !== 'ready' || view !== 'board' || creating) return;
      e.preventDefault();
      useBoard.getState().openCreate(null);
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, []);
}
