// The module registry: the sidebar and the app shell read this list; nothing else hard-codes modules.
import type { ModuleDef } from './types';
import { boardModule } from './board';
import { notesModule } from './notes';
import { drawingsModule } from './drawings';
import { reportModule } from './report';
import { toolsModule } from './tools';

export const MODULES: ModuleDef[] = [boardModule, notesModule, drawingsModule, reportModule, toolsModule];

export const findModule = (id: string) => MODULES.find((m) => m.id === id);
export type { ModuleDef } from './types';
