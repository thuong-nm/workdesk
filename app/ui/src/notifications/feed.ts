// What the bell lists and counts, worked out from the stores' state. Pure, so the rules are easy to read and test.
import type { DueTask, GeneralNotification, Invitation, SyncStatus, UpdateInfo } from '@/lib/api';
import { compareVersions, type ReleaseNote } from './releaseNotes';
import { dueKey, invitationKey, type ProfileRead } from './readState';

export type NotificationTab = 'all' | 'general' | 'invitations' | 'updates' | 'due';
export const NOTIFICATION_TABS: readonly NotificationTab[] = ['all', 'general', 'invitations', 'updates', 'due'];

/** Sync failing for this long (with no success since) becomes a notification. */
export const SYNC_FAILING_MS = 30 * 60_000;

/**
 * A sync problem only the user can fix: the sign-in has ended, the app is too old for the server, or syncing has kept
 * failing for half an hour. `key` changes with each new occurrence, so marking one read doesn't hide the next.
 */
export interface SyncProblem {
  kind: 'signedOut' | 'outdated' | 'failing';
  key: string;
}

/** `errorSince`: when this session first saw the sync failing (cleared by a successful sync). */
export function syncProblem(signedIn: boolean, sync: SyncStatus | null, errorSince: number | null, now: number): SyncProblem | null {
  if (!signedIn || !sync) return null;
  if (sync.state === 'signedOut' || sync.lastErrorCode === 'signed_out' || sync.lastErrorCode === 'wrong_account') {
    return { kind: 'signedOut', key: 'signedOut' };
  }
  if (sync.lastErrorCode === 'unsupported_protocol') return { kind: 'outdated', key: 'outdated' };
  if (sync.state === 'error' && errorSince !== null && now - errorSince >= SYNC_FAILING_MS) {
    return { kind: 'failing', key: `failing|${errorSince}` };
  }
  return null;
}

/** The release notes the bell offers: those of this version and older (newer ones are not released here yet). */
export const notesUpTo = (notes: ReleaseNote[], version: string | null) =>
  version ? notes.filter((n) => compareVersions(n.version, version) <= 0) : notes;

export interface FeedInput {
  /** Whose read marks `read` holds; null until known (then nothing of the profile counts as new). */
  profile: string | null;
  read: ProfileRead;
  /** Newest first; their read state comes with them (it is kept in the database, not in `read`). */
  general: GeneralNotification[];
  invitations: Invitation[];
  due: DueTask[];
  /** Release notes, newest first. */
  notes: ReleaseNote[];
  version: string | null;
  /** Newest release-notes version seen; null = not known yet (none counts as new). */
  notesSeen: string | null;
  /** An update downloaded and ready to install. */
  update: UpdateInfo | null;
  updateSeen: string | null;
  sync: SyncProblem | null;
}

export interface Feed {
  /** In the General tab, newest first. */
  general: GeneralNotification[];
  /** The unread ones (All lists only these). */
  newGeneral: GeneralNotification[];
  invitations: Invitation[];
  due: DueTask[];
  /** In the Updates tab, newest first. */
  notes: ReleaseNote[];
  /** The ones not seen yet (they start expanded; All lists only these). */
  newNotes: ReleaseNote[];
  update: UpdateInfo | null;
  sync: SyncProblem | null;
  isNewGeneral: (n: GeneralNotification) => boolean;
  isNewInvitation: (i: Invitation) => boolean;
  isNewDue: (t: DueTask) => boolean;
  updateNew: boolean;
  syncNew: boolean;
  /** New per tab, and in all (the badge). */
  unread: Record<NotificationTab, number>;
  /**
   * What each tab lists that wants attention: the unread general notifications, every invitation, every due task, the
   * new updates (a ready update and unread notes); All adds the sync problem. Read general notifications and older
   * release notes stay in their tabs without counting.
   */
  counts: Record<NotificationTab, number>;
}

export function buildFeed(input: FeedInput): Feed {
  const { profile, read, general, invitations, due, update, sync } = input;
  const notes = notesUpTo(input.notes, input.version);
  const seen = input.notesSeen;
  const newNotes = seen ? notes.filter((n) => compareVersions(n.version, seen) > 0) : [];
  const readInvitations = new Set(read.invitations);
  const readDue = new Set(read.due);
  const known = profile !== null;
  // Read in the database, so known whatever the profile.
  const isNewGeneral = (n: GeneralNotification) => !n.read;
  const isNewInvitation = (i: Invitation) => known && !readInvitations.has(invitationKey(i));
  const isNewDue = (t: DueTask) => known && !readDue.has(dueKey(t));
  const updateNew = !!update && input.updateSeen !== update.version;
  const syncNew = known && !!sync && read.sync !== sync.key;

  const newGeneral = general.filter(isNewGeneral);
  const newInvitations = invitations.filter(isNewInvitation).length;
  const newDue = due.filter(isNewDue).length;
  const newUpdates = newNotes.length + (updateNew ? 1 : 0);
  const updates = newNotes.length + (update ? 1 : 0);
  return {
    general,
    newGeneral,
    invitations,
    due,
    notes,
    newNotes,
    update,
    sync,
    isNewGeneral,
    isNewInvitation,
    isNewDue,
    updateNew,
    syncNew,
    unread: {
      all: newGeneral.length + newInvitations + newDue + newUpdates + (syncNew ? 1 : 0),
      general: newGeneral.length,
      invitations: newInvitations,
      updates: newUpdates,
      due: newDue,
    },
    counts: {
      all: (sync ? 1 : 0) + newGeneral.length + invitations.length + due.length + updates,
      general: newGeneral.length,
      invitations: invitations.length,
      updates,
      due: due.length,
    },
  };
}
