import { S } from '@/lib/strings';
import type { ModuleDef } from '../types';
import { NotesModule } from './NotesModule';
import { useNotes } from './store';
import { notesTrash } from './trash';

export const notesModule: ModuleDef = {
  id: 'notes',
  get name() {
    return S.notes.title;
  },
  icon: 'note',
  Component: NotesModule,
  onDataChanged: () => void useNotes.getState().reload(),
  onProfileChanged: () => useNotes.getState().resetForProfile(),
  trash: [notesTrash],
};
