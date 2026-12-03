// What the bell has shown as read, kept on this device only (localStorage). Every access is wrapped: storage can be
// missing, blocked or full, and then notifications simply count as new again.
import type { DueTask, Invitation } from '@/lib/api';

const PREFIX = 'workdesk.notifications';

/** Read marks of one profile (the local one, or an account). */
export interface ProfileRead {
  /** `invitationKey`s. */
  invitations: string[];
  /** `dueKey`s. */
  due: string[];
  /** The `SyncProblem.key` marked read, while that problem lasts. */
  sync: string | null;
}

export const EMPTY_READ: ProfileRead = { invitations: [], due: [], sync: null };

/** A new invitation after a decline (a later `invitedAt`) notifies again. */
export const invitationKey = (i: Pick<Invitation, 'projectId' | 'invitedAt'>) => `${i.projectId}|${i.invitedAt}`;
/** A task whose due date changes notifies again. */
export const dueKey = (t: Pick<DueTask, 'id' | 'dueDate'>) => `${t.id}|${t.dueDate}`;

const strings = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : []);

export function loadProfileRead(profile: string): ProfileRead {
  try {
    const raw = window.localStorage.getItem(`${PREFIX}.read.${profile}`);
    if (!raw) return EMPTY_READ;
    const v = JSON.parse(raw) as Partial<Record<keyof ProfileRead, unknown>>;
    return { invitations: strings(v.invitations), due: strings(v.due), sync: typeof v.sync === 'string' ? v.sync : null };
  } catch {
    return EMPTY_READ;
  }
}

export function saveProfileRead(profile: string, read: ProfileRead) {
  try {
    window.localStorage.setItem(`${PREFIX}.read.${profile}`, JSON.stringify(read));
  } catch {
    // Not kept: these count as new again next time.
  }
}

/** App-level marks: `notesSeen` = the newest release-notes version seen; `updateSeen` = the ready update seen. */
export type AppMark = 'notesSeen' | 'updateSeen';

export function loadAppMark(name: AppMark): string | null {
  try {
    return window.localStorage.getItem(`${PREFIX}.${name}`);
  } catch {
    return null;
  }
}

export function saveAppMark(name: AppMark, value: string) {
  try {
    window.localStorage.setItem(`${PREFIX}.${name}`, value);
  } catch {
    // Not kept: shown as new again next time.
  }
}
