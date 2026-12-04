import { S } from '@/lib/strings';
import type { ModuleDef } from '../types';
import { DrawingsModule } from './DrawingsModule';
import { useDrawings } from './store';
import { drawingsTrash } from './trash';

export const drawingsModule: ModuleDef = {
  id: 'drawings',
  get name() {
    return S.drawings.title;
  },
  icon: 'pencil',
  Component: DrawingsModule,
  onDataChanged: () => void useDrawings.getState().reload(),
  onProfileChanged: () => useDrawings.getState().resetForProfile(),
  trash: [drawingsTrash],
};
