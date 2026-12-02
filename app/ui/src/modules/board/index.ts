import type { ModuleDef } from '../types';
import { BoardModule } from './BoardModule';
import { TypesSettings } from './components/TypesSettings';
import { useBoard } from './store';

export const boardModule: ModuleDef = {
  id: 'board',
  name: 'Board',
  icon: 'board',
  Component: BoardModule,
  onDataChanged: () => void useBoard.getState().reload(),
  onProfileChanged: () => void useBoard.getState().resetForProfile(),
  settings: [{ id: 'types', title: 'Types', Component: TypesSettings }],
};
