// A vi.fn() for every `api` method, with defaults that serve the fixtures. Use with:
//   vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
import { vi, type Mock } from 'vitest';
import type { Api, NewNote, Note, NoteFilter, NotePatch, SyncStatus, TaskFilter, TaskPatch } from '@/lib/api';
import * as fx from './fixtures';

type MockApi = { [K in keyof Api]: Mock<Api[K]> };

export const mockApi = {} as MockApi;

/** The handler the App registered for `workdesk://data-changed`. */
export let dataChangedHandler: (() => void) | null = null;
/** The handler the App registered for `workdesk://profile-changed`. */
export let profileChangedHandler: (() => void) | null = null;
/** The handler the App registered for `workdesk://sync-status`. */
export let syncStatusHandler: ((status: SyncStatus) => void) | null = null;

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
const allNotes = () => [...fx.notes, fx.trashedNote];
const findNote = (id: string): Note => {
  const n = allNotes().find((x) => x.id === id);
  if (!n) throw { code: 'not_found', message: 'No note with that id.' };
  return clone(n);
};

export function resetMockApi() {
  dataChangedHandler = null;
  profileChangedHandler = null;
  syncStatusHandler = null;
  const fns: Partial<Record<keyof Api, (...args: never[]) => unknown>> = {
    boardListColumns: async () => clone(fx.columns),
    boardListTasks: async (filter: TaskFilter) =>
      clone(fx.tasks).filter(
        (t) =>
          (!filter.taskType || t.typeId === filter.taskType) &&
          (!filter.assignee || t.assignees.some((p) => p.id === filter.assignee)) &&
          (!filter.text || t.title.toLowerCase().includes(filter.text.toLowerCase())),
      ),
    boardListTypes: async () => clone(fx.types),
    boardListPeople: async () => clone(fx.people),
    boardListSources: async () => ['Họp tuần'],
    boardListTrash: async () => [],
    boardGetTask: async (id: string) => clone(fx.tasks.find((t) => t.id === id)!),
    boardCreateTask: async () => ({ ...clone(fx.tasks[1]), id: 'new' }),
    boardUpdateTask: async (id: string, patch: TaskPatch) => {
      const { assignees, taskType: _t, ...rest } = patch;
      const task = { ...clone(fx.tasks.find((t) => t.id === id)!), ...rest };
      if (assignees) task.assignees = assignees.map((name, i) => fx.people.find((p) => p.name === name) ?? { id: `new${i}`, name });
      return task;
    },
    boardMoveTask: async (id: string) => clone(fx.tasks.find((t) => t.id === id)!),
    boardDeleteTask: async (id: string) => ({ ...clone(fx.tasks.find((t) => t.id === id)!), deleted: true }),
    boardDeleteColumn: async () => null,
    boardMoveColumn: async (id: string) => clone(fx.columns.find((c) => c.id === id)!),
    notesList: async (filter: NoteFilter) =>
      clone(fx.notes).filter((n) => {
        const q = filter.text?.toLowerCase();
        return !q || q.split(/\s+/).every((w) => `${n.title} ${n.body}`.toLowerCase().includes(w));
      }),
    notesGet: async (id: string) => findNote(id),
    notesCreate: async (input: NewNote) => ({
      id: 'n-new',
      title: input.title?.trim() || 'Untitled',
      body: input.body ?? '',
      pinned: !!input.pinned,
      createdAt: Date.now(),
      updatedAt: Date.now(),
      deleted: false,
    }),
    notesUpdate: async (id: string, patch: NotePatch) => {
      const n = findNote(id);
      const onlyPin = Object.keys(patch).every((k) => k === 'pinned');
      return { ...n, ...patch, updatedAt: onlyPin ? n.updatedAt : Date.now() };
    },
    notesDelete: async (id: string) => ({ ...findNote(id), deleted: true }),
    notesRestore: async (id: string) => ({ ...findNote(id), deleted: false }),
    notesPurge: async () => null,
    notesListTrash: async () => [],
    notesEmptyTrash: async () => 0,
    notesExport: async () => null,
    notesImport: async (paths: string[]) =>
      paths.map((p, i) => ({
        id: `n-imp${i}`,
        title: p.split('/').pop()!.replace(/\.(md|markdown|txt)$/i, ''),
        body: '',
        pinned: false,
        createdAt: Date.now(),
        updatedAt: Date.now(),
        deleted: false,
      })),
    canPickFiles: () => true,
    pickMarkdownFiles: async () => [],
    pickSavePath: async () => null,
    settingsGet: async () => null,
    settingsSet: async () => null,
    appInfo: async () => clone(fx.appInfo),
    updateSupport: async () => ({ supported: false, currentVersion: '0.1.0', reason: "Development builds don't update themselves." }),
    updateCheck: async () => null,
    updateDownload: async () => '0.2.0',
    updateInstall: async () => undefined,
    openUrl: async () => undefined,
    onDataChanged: async (handler: () => void) => {
      dataChangedHandler = handler;
      return () => {
        dataChangedHandler = null;
      };
    },
    accountStatus: async () => clone(fx.signedOut),
    accountProviders: async () => ['google'],
    accountSignInGoogle: async () => ({ kind: 'signedIn', status: clone(fx.signedIn) }),
    accountCancelSignIn: async () => null,
    accountFinishSignIn: async () => clone(fx.signedIn),
    accountSignOut: async () => clone(fx.signedOut),
    syncStatus: async () => clone(fx.syncDisabled),
    syncNow: async () => null,
    onProfileChanged: async (handler: () => void) => {
      profileChangedHandler = handler;
      return () => {
        profileChangedHandler = null;
      };
    },
    onSyncStatus: async (handler: (status: SyncStatus) => void) => {
      syncStatusHandler = handler;
      return () => {
        syncStatusHandler = null;
      };
    },
  };
  const names: (keyof Api)[] = [
    'boardListColumns', 'boardCreateColumn', 'boardRenameColumn', 'boardSetColumnColor', 'boardMoveColumn', 'boardDeleteColumn',
    'boardListTasks', 'boardGetTask', 'boardCreateTask', 'boardUpdateTask', 'boardMoveTask', 'boardDeleteTask', 'boardRestoreTask',
    'boardPurgeTask', 'boardListTrash', 'boardEmptyTrash', 'boardListTypes', 'boardCreateType', 'boardUpdateType', 'boardDeleteType',
    'boardListPeople', 'boardListSources',
    'notesList', 'notesGet', 'notesCreate', 'notesUpdate', 'notesDelete', 'notesRestore', 'notesPurge', 'notesListTrash',
    'notesEmptyTrash', 'notesExport', 'notesImport', 'canPickFiles', 'pickMarkdownFiles', 'pickSavePath',
    'search', 'settingsGet', 'settingsSet', 'appInfo', 'updateSupport', 'updateCheck',
    'updateDownload', 'updateInstall', 'onDataChanged', 'openUrl',
    'accountStatus', 'accountProviders', 'accountSignInGoogle', 'accountCancelSignIn', 'accountFinishSignIn', 'accountSignOut',
    'syncStatus', 'syncNow', 'onProfileChanged', 'onSyncStatus',
  ];
  for (const n of names) {
    (mockApi as Record<string, Mock>)[n] = vi.fn(fns[n] ?? (async () => null));
  }
}

resetMockApi();
