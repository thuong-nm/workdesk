import { useEffect } from 'react';
import { isTypingTarget } from '@/lib/sketch';
import { useDrawings } from '../store';
import { useEditor } from '../editorStore';

/** `N` (not while typing or writing on the sheet, no modifiers, no dialog open) creates a drawing — like `N` in Notes. */
export function useNewDrawingShortcut() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== 'n' || e.ctrlKey || e.metaKey || e.altKey || e.repeat) return;
      if (isTypingTarget(e.target) || document.querySelector('[aria-modal="true"]')) return;
      if (useDrawings.getState().status !== 'ready' || useEditor.getState().editingId) return;
      e.preventDefault();
      void useDrawings.getState().createDrawing();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, []);
}
