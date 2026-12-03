import type { ComponentType } from 'react';
import type { IconName } from '@/components/sketch/Icon';

/** A settings section a module contributes (Settings shows them in a tab named after the module). */
export interface ModuleSettingsSection {
  id: string;
  /** Shown text: a getter over `S`, so it follows the language in use. */
  title: string;
  Component: ComponentType;
}

/** Something in the trash, whatever its kind: what the Trash view lists, searches, previews and acts on. */
export interface TrashItem {
  /** The item's own id (a task id, a note id); unique within its source. */
  id: string;
  /** The `TrashSource.id` it comes from. */
  source: string;
  title: string;
  /** Its text as Markdown: searched, cut into the one-line snippet, and shown read-only when the row is opened. */
  body: string;
  /** Where it was before, as shown ("Website relaunch", "Notes"). */
  origin: string;
  /** ms epoch: when it went to the trash (the list is newest first, every kind together). */
  trashedAt: number;
  /** It belongs to a shared project: deleting it forever deletes it for every member (the view warns). */
  shared?: boolean;
  /** Whatever else the source needs to act on it (a task's board id). */
  ref?: string;
}

/**
 * A module's soft-deleted items, as the unified Trash view sees them. The view's kind chips, search, restore, delete
 * forever and "Empty trash" all come from the registered sources, so a new kind of trash plugs in by giving its module
 * a `trash` (docs/ipc.md → Trash, "Adding a kind of trash later") — the view itself does not change.
 */
export interface TrashSource {
  /** Stable id (the module's id). */
  id: string;
  /** The kind's name on its chip ("Board", "Notes"): a getter over `S`. */
  label: string;
  icon: IconName;
  /** Everything of this kind in the trash. */
  list: () => Promise<TrashItem[]>;
  /** Puts it back where it was (and refreshes whatever the module shows). Rejects with the API error. */
  restore: (item: TrashItem) => Promise<void>;
  /** Deletes it for good. Rejects with the API error. */
  purge: (item: TrashItem) => Promise<void>;
  /**
   * Deletes these items for good, in as few calls as it can; resolves with how many went. Without it the view purges
   * them one by one.
   */
  emptyAll?: (items: TrashItem[]) => Promise<number>;
}

/** A workspace module (Board, Notes …). Register it in `src/modules/index.ts`. */
export interface ModuleDef {
  id: string;
  /** Shown text: a getter over `S`, so it follows the language in use. */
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
  /** Its kinds of items in the trash, for the unified Trash view (see `TrashSource`): a chip each. */
  trash?: TrashSource[];
}
