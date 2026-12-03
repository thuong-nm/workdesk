import type { ComponentType } from 'react';
import type { IconName } from '@/components/sketch/Icon';

/** A settings section a module contributes (Settings shows them in a tab named after the module). */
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
  /**
   * Called on `workdesk://profile-changed` (sign-in / sign-out switched database): drop everything shown from the
   * previous database at once, then load again.
   */
  onProfileChanged?: () => void;
  settings?: ModuleSettingsSection[];
}
