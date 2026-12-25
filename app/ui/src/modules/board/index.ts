import { S } from '@/lib/strings';
import type { ModuleDef } from '../types';
import { BoardModule } from './BoardModule';
import { AutoTrashSettings } from './components/AutoTrashSettings';
import { TypesSettings } from './components/TypesSettings';
import { FieldsSettings } from './components/FieldsSettings';
import { useBoard } from './store';
import { boardTrash, fieldTrash } from './trash';

export const boardModule: ModuleDef = {
  id: 'board',
  get name() {
    return S.board.title;
  },
  icon: 'board',
  Component: BoardModule,
  onDataChanged: () => void useBoard.getState().reload(),
  onProfileChanged: () => void useBoard.getState().resetForProfile(),
  settings: [
    {
      id: 'types',
      get title() {
        return S.settings.types;
      },
      Component: TypesSettings,
    },
    {
      id: 'fields',
      get title() {
        return S.fields.title;
      },
      Component: FieldsSettings,
    },
    {
      id: 'autoTrash',
      get title() {
        return S.settings.finishedTasks;
      },
      Component: AutoTrashSettings,
    },
  ],
  trash: [boardTrash, fieldTrash],
};
