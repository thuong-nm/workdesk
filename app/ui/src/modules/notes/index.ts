import type { ModuleDef } from '../types';
import { NotesModule } from './NotesModule';
import { useNotes } from './store';

export const notesModule: ModuleDef = {
  id: 'notes',
  name: 'Notes',
  icon: 'note',
  Component: NotesModule,
  onDataChanged: () => void useNotes.getState().reload(),
  onProfileChanged: () => useNotes.getState().resetForProfile(),
};
