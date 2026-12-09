// A vi.fn() for every `api` method, with defaults that serve the fixtures. Use with:
//   vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
import { vi, type Mock } from 'vitest';
import type {
  ActivityQuery,
  Api,
  BackgroundChanges,
  Field,
  FieldChanges,
  FieldValue,
  NewField,
  NewNote,
  Note,
  NoteFilter,
  NotePatch,
  NotificationOpen,
  Position,
  Project,
  ProjectChanges,
  ProjectsState,
  SyncStatus,
  TaskFilter,
  TaskPatch,
  TaskUpdate,
} from '@/lib/api';
import * as fx from './fixtures';

type MockApi = { [K in keyof Api]: Mock<Api[K]> };

export const mockApi = {} as MockApi;

/** The handler the App registered for `workdesk://data-changed`. */
export let dataChangedHandler: (() => void) | null = null;
/** The handler the App registered for `workdesk://profile-changed`. */
export let profileChangedHandler: (() => void) | null = null;
/** The handler the App registered for `workdesk://sync-status`. */
export let syncStatusHandler: ((status: SyncStatus) => void) | null = null;
/** The handler the App registered for `workdesk://projects-changed`. */
export let projectsChangedHandler: ((state: ProjectsState) => void) | null = null;
/** The App's `workdesk://open-project` listener (a link waits in Rust). */
export let openProjectHandler: (() => void) | null = null;
/** The App's `workdesk://notification-open` listener (a system notification was clicked). */
export let notificationOpenHandler: ((open: NotificationOpen) => void) | null = null;

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
let updateSeq = 0;
let fieldSeq = 0;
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
  projectsChangedHandler = null;
  openProjectHandler = null;
  notificationOpenHandler = null;
  const fns: Partial<Record<keyof Api, (...args: never[]) => unknown>> = {
    boardListColumns: async () => clone(fx.columns),
    boardListTasks: async (filter: TaskFilter) =>
      clone(fx.tasks).filter(
        (t) =>
          (!filter.taskType || t.typeId === filter.taskType) &&
          (!filter.assignee || t.assignees.some((p) => p.id === filter.assignee)) &&
          (!filter.text || t.title.toLowerCase().includes(filter.text.toLowerCase())),
      ),
    // My Board: the fixtures' tasks are all on one board.
    boardListAllTasks: async (filter: TaskFilter) =>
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
    boardListTrashAll: async () => [],
    boardEmptyTrash: async () => 0,
    boardSetColumnDone: async (column: string, done: boolean) => ({ ...clone(fx.columns.find((c) => c.id === column)!), done }),
    notificationsDue: async () => [],
    notificationsGeneral: async () => [],
    notificationsMarkRead: async () => null,
    reportActivity: async (q: ActivityQuery) => ({
      from: q.from,
      to: q.to,
      me: '',
      authors: [],
      unattributedHidden: 0,
      summary: { tasks: 0, done: 0, created: 0, updates: 0, moves: 0 },
      boards: [],
    }),
    backgroundGet: async () => clone(fx.background),
    backgroundSet: async (settings: BackgroundChanges) => ({ ...clone(fx.background), ...settings }),
    appSetLocale: async () => null,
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
    boardListFields: async (includeDeleted?: boolean) => clone(fx.fields).filter((f) => includeDeleted || !f.deleted),
    boardCreateField: async (input: NewField): Promise<Field> => ({
      id: `f-new${++fieldSeq}`,
      name: input.name,
      kind: input.kind,
      options: (input.options ?? []).map((o, i) => ({ id: `o-new${i}`, ...o })),
      showOnCard: false,
      sortKey: 'z',
      deleted: false,
      createdAt: 1,
      updatedAt: 1,
    }),
    boardUpdateField: async (field: string, changes: FieldChanges) => {
      const f = clone(fx.fields).find((x) => x.id === field)!;
      const options = changes.options?.map((o, i) => ({ id: o.id ?? `o-new${++fieldSeq}${i}`, name: o.name, color: o.color }));
      return { ...f, ...changes, options: options ?? f.options };
    },
    boardMoveField: async (field: string, _position: Position) => clone(fx.fields.find((x) => x.id === field)!),
    boardDeleteField: async () => null,
    boardRestoreField: async () => null,
    boardPurgeField: async () => null,
    boardListFieldTrashAll: async () => [],
    boardSetFieldValue: async (_task: string, _field: string, value: FieldValue) => value,
    boardListTaskUpdates: async (task: string) => clone(fx.taskUpdates).filter((u) => u.taskId === task),
    boardAddTaskUpdate: async (task: string, text: string, at?: number): Promise<TaskUpdate> => {
      const t = Date.now();
      return { id: `u-new${++updateSeq}`, taskId: task, at: at ?? t, text, author: '', authorPerson: '', createdAt: t, updatedAt: t, kind: '', fromColumn: '', toColumn: '' };
    },
    boardUpdateTaskUpdate: async (update: string, changes: { at?: number; text?: string }) => {
      const u = clone(fx.taskUpdates).find((x) => x.id === update);
      if (!u) throw { code: 'not_found', message: 'No update with that id.' };
      return { ...u, ...changes, updatedAt: Date.now() };
    },
    boardDeleteTaskUpdate: async () => null,
    boardRestoreTaskUpdate: async (update: string) => clone(fx.taskUpdates.find((x) => x.id === update)!),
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
    // Drawings: none by default (tests of the module set their own).
    drawingsList: async () => [],
    drawingsListTrash: async () => [],
    drawingsEmptyTrash: async () => 0,
    canPickFiles: () => true,
    pickMarkdownFiles: async () => [],
    pickSavePath: async () => null,
    pickDrawingSavePath: async () => null,
    pickToolSavePath: async () => null,
    pickFolder: async () => null,
    filesSaveToFolder: async (folder: string, name: string) => `${folder}/${name}`,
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
    accountSetAvatar: async (avatar: string) => ({ ...clone(fx.signedIn), user: { ...clone(fx.user), avatar, avatarCustom: true } }),
    accountRemoveAvatar: async () => clone(fx.signedIn),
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
    // Projects: the local profile's personal board by default (tests of the account profile set their own lists).
    boardMoveTaskToProject: async (task: string) => ({ ...clone(fx.tasks.find((t) => t.id === task)!), id: `${task}-moved` }),
    projectsList: async () => [clone(fx.localBoard)],
    projectsCurrent: async () => clone(fx.localBoard),
    projectsSetCurrent: async (project: string): Promise<Project> => {
      const p = [fx.localBoard, ...fx.accountBoards()].find((x) => x.id === project);
      if (!p) throw { code: 'not_found', message: 'No board with that id.' };
      return { ...clone(p), current: true };
    },
    projectsCreate: async (name: string, code: string, icon?: string): Promise<Project> => ({
      ...clone(fx.ownedProject),
      id: 'w-new',
      name,
      code: code.toUpperCase(),
      icon: icon ?? '',
      members: [clone(fx.ownedProject.members[0])],
      invites: [],
      registered: false,
      current: false,
    }),
    projectsRename: async (project: string, name: string) => ({ ...clone(fx.accountBoards().find((p) => p.id === project)!), name }),
    projectsUpdate: async (project: string, changes: ProjectChanges) => ({
      ...clone(fx.accountBoards().find((p) => p.id === project)!),
      ...changes,
      ...(changes.code ? { code: changes.code.toUpperCase() } : {}),
    }),
    projectsDelete: async () => null,
    projectsInvite: async (_project: string, email: string, role: string) => ({ email, invitedAt: Date.now(), role, emailed: true }),
    projectsSetMemberRole: async () => null,
    projectsCancelInvite: async () => null,
    projectsRemoveMember: async () => null,
    projectsLeave: async () => null,
    projectsInvitations: async () => [],
    projectsJoin: async () => null,
    projectsDecline: async () => null,
    onProjectsChanged: async (handler: (state: ProjectsState) => void) => {
      projectsChangedHandler = handler;
      return () => {
        projectsChangedHandler = null;
      };
    },
    appTakeOpenRequest: async () => null,
    onOpenProject: async (handler: () => void) => {
      openProjectHandler = handler;
      return () => {
        openProjectHandler = null;
      };
    },
    onNotificationOpen: async (handler: (open: NotificationOpen) => void) => {
      notificationOpenHandler = handler;
      return () => {
        notificationOpenHandler = null;
      };
    },
  };
  const names: (keyof Api)[] = [
    'boardListColumns', 'boardCreateColumn', 'boardRenameColumn', 'boardSetColumnColor', 'boardMoveColumn', 'boardDeleteColumn',
    'boardListTasks', 'boardListAllTasks', 'boardGetTask', 'boardCreateTask', 'boardUpdateTask', 'boardMoveTask', 'boardDeleteTask', 'boardRestoreTask',
    'boardPurgeTask', 'boardListTrash', 'boardEmptyTrash', 'boardListTypes', 'boardCreateType', 'boardUpdateType', 'boardDeleteType',
    'boardListPeople', 'boardListSources',
    'boardListFields', 'boardCreateField', 'boardUpdateField', 'boardMoveField', 'boardDeleteField', 'boardRestoreField',
    'boardPurgeField', 'boardListFieldTrashAll',
    'boardSetFieldValue',
    'boardListTaskUpdates', 'boardAddTaskUpdate', 'boardUpdateTaskUpdate', 'boardDeleteTaskUpdate', 'boardRestoreTaskUpdate',
    'notesList', 'notesGet', 'notesCreate', 'notesUpdate', 'notesDelete', 'notesRestore', 'notesPurge', 'notesListTrash',
    'notesEmptyTrash', 'notesExport', 'notesImport', 'canPickFiles', 'pickMarkdownFiles', 'pickSavePath',
    'drawingsList', 'drawingsGet', 'drawingsOpen', 'drawingsCreate', 'drawingsUpdate', 'drawingsDelete', 'drawingsRestore',
    'drawingsPurge', 'drawingsListTrash', 'drawingsEmptyTrash', 'drawingsApply', 'drawingsExport', 'pickDrawingSavePath',
    'search', 'settingsGet', 'settingsSet', 'appInfo', 'updateSupport', 'updateCheck',
    'updateDownload', 'updateInstall', 'onDataChanged', 'openUrl',
    'accountStatus', 'accountProviders', 'accountSignInGoogle', 'accountCancelSignIn', 'accountFinishSignIn', 'accountSignOut',
    'accountSetAvatar', 'accountRemoveAvatar',
    'syncStatus', 'syncNow', 'onProfileChanged', 'onSyncStatus',
    'boardMoveTaskToProject', 'projectsList', 'projectsCurrent', 'projectsSetCurrent', 'projectsCreate', 'projectsRename', 'projectsUpdate',
    'projectsDelete', 'projectsInvite', 'projectsCancelInvite', 'projectsRemoveMember', 'projectsLeave', 'projectsInvitations',
    'projectsJoin', 'projectsDecline', 'onProjectsChanged', 'projectsSetMemberRole', 'appTakeOpenRequest', 'onOpenProject',
    'boardSetColumnDone', 'boardListTrashAll', 'notificationsDue', 'notificationsGeneral', 'notificationsMarkRead',
    'backgroundGet', 'backgroundSet', 'appSetLocale', 'onNotificationOpen', 'reportActivity',
    'filesSave', 'filesSaveToFolder', 'pickToolSavePath', 'pickFolder',
  ];
  for (const n of names) {
    (mockApi as Record<string, Mock>)[n] = vi.fn(fns[n] ?? (async () => null));
  }
}

resetMockApi();
