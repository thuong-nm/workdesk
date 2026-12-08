import { S } from '@/lib/strings';
import type { ModuleDef } from '../types';
import { ToolsModule } from './ToolsModule';

/** Tools: developer utilities that run in the UI, offline (DECISIONS D130). No data, so no reload, profile or trash. */
export const toolsModule: ModuleDef = {
  id: 'tools',
  get name() {
    return S.tools.title;
  },
  icon: 'tools',
  Component: ToolsModule,
};
