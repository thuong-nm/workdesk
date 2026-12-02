import type { ComponentType } from 'react';
import type { IconName } from '@/components/sketch/Icon';

/** A settings section a module contributes (Settings lists them before the global sections). */
export interface ModuleSettingsSection {
  id: string;
  title: string;
  Component: ComponentType;
}

/** A workspace module (Board today; Notes … later). Register it in `src/modules/index.ts`. */
export interface ModuleDef {
  id: string;
  name: string;
  icon: IconName;
  Component: ComponentType;
  /** Called on `workdesk://data-changed` (another process wrote to the database). */
  onDataChanged?: () => void;
  settings?: ModuleSettingsSection[];
}
