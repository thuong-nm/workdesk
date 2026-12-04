import type {
  AccountStatus,
  AppInfo,
  BackgroundSettings,
  Column,
  Field,
  GeneralNotification,
  Invitation,
  Note,
  Person,
  Project,
  ProjectMember,
  SyncStatus,
  Task,
  TaskType,
  TaskUpdate,
} from '@/lib/api';

export const columns: Column[] = [
  { id: 'c1', name: 'Pending', color: 'pencil', sortKey: 'a', taskCount: 2, done: false, createdAt: 1, updatedAt: 1 },
  { id: 'c2', name: 'Inprocess', color: 'blue', sortKey: 'b', taskCount: 1, done: false, createdAt: 1, updatedAt: 1 },
  { id: 'c3', name: 'Done', color: 'green', sortKey: 'c', taskCount: 0, done: true, createdAt: 1, updatedAt: 1 },
];

export const types: TaskType[] = [
  { id: 't1', name: 'Bug', color: 'pink', sortKey: 'a' },
  { id: 't2', name: 'Họp', color: 'orange', sortKey: 'b' },
];

export const people: Person[] = [
  { id: 'p1', name: 'Đặng Thuỳ Trâm' },
  { id: 'p2', name: 'Nguyễn Văn An' },
];

const base = {
  // The personal board of the signed-in account (the local profile's tasks never name their board).
  projectId: 'w-me',
  description: '',
  sourceDetail: '',
  createdBy: '',
  createdByPerson: '',
  sortKey: 'a',
  startDate: null,
  dueDate: null,
  priority: null,
  values: {},
  createdAt: 1_700_000_000_000,
  updatedAt: 1_700_000_000_000,
  deleted: false,
};

const fieldBase = { showOnCard: false, deleted: false, createdAt: 1, updatedAt: 1, options: [] };

/** Custom fields in order; the last one is deleted. */
export const fields: Field[] = [
  {
    ...fieldBase,
    id: 'f-pri',
    name: 'Priority',
    kind: 'select',
    sortKey: 'a',
    showOnCard: true,
    options: [
      { id: 'o-high', name: 'High', color: 'red' },
      { id: 'o-low', name: 'Low', color: 'green' },
    ],
  },
  { ...fieldBase, id: 'f-est', name: 'Estimate', kind: 'number', sortKey: 'b', showOnCard: true },
  {
    ...fieldBase,
    id: 'f-area',
    name: 'Area',
    kind: 'multi_select',
    sortKey: 'c',
    showOnCard: true,
    options: [
      { id: 'o-ui', name: 'Giao diện', color: 'blue' },
      { id: 'o-rust', name: 'Rust', color: 'orange' },
    ],
  },
  { ...fieldBase, id: 'f-ok', name: 'Reviewed', kind: 'checkbox', sortKey: 'd', showOnCard: true },
  { ...fieldBase, id: 'f-rel', name: 'Release', kind: 'date', sortKey: 'e', showOnCard: true },
  { ...fieldBase, id: 'f-spec', name: 'Spec', kind: 'url', sortKey: 'f' },
  { ...fieldBase, id: 'f-cust', name: 'Customer', kind: 'text', sortKey: 'g' },
  { ...fieldBase, id: 'f-old', name: 'Old', kind: 'text', sortKey: 'h', deleted: true },
];

export const tasks: Task[] = [
  {
    ...base,
    id: 'k1',
    number: 1,
    code: '#00001',
    title: 'Sửa lỗi tiếng Việt',
    columnId: 'c1',
    columnName: 'Pending',
    typeId: 't1',
    typeName: 'Bug',
    typeColor: 'pink',
    source: 'https://github.com/example/workdesk/issues/12',
    assignees: [people[0]],
    description: '## Mô tả\nXem [issue](https://example.com/x).',
  },
  {
    ...base,
    id: 'k2',
    number: 2,
    code: '#00002',
    title: 'Viết tài liệu',
    columnId: 'c1',
    columnName: 'Pending',
    typeId: null,
    typeName: null,
    typeColor: null,
    source: 'Họp tuần',
    assignees: [],
  },
  {
    ...base,
    id: 'k3',
    number: 3,
    code: '#00003',
    title: 'Kéo thả thẻ',
    columnId: 'c2',
    columnName: 'Inprocess',
    typeId: 't2',
    typeName: 'Họp',
    typeColor: 'orange',
    source: '',
    assignees: [people[0], people[1]],
  },
];

/** Updates of task k1, newest first. */
export const taskUpdates: TaskUpdate[] = [
  {
    id: 'u2',
    taskId: 'k1',
    at: Date.UTC(2026, 11, 2, 9, 15),
    text: 'Gửi bản sửa cho An.\nCòn thiếu test.',
    author: 'Đặng Thuỳ Trâm',
    createdAt: Date.UTC(2026, 11, 2, 9, 16),
    updatedAt: Date.UTC(2026, 11, 2, 9, 16),
    kind: '',
    fromColumn: '',
    toColumn: '',
    authorPerson: '',
  },
  {
    id: 'u1',
    taskId: 'k1',
    at: Date.UTC(2026, 10, 28, 14, 30),
    text: 'Tái hiện được lỗi.',
    author: '',
    createdAt: Date.UTC(2026, 10, 28, 14, 31),
    updatedAt: Date.UTC(2026, 10, 28, 14, 31),
    kind: '',
    fromColumn: '',
    toColumn: '',
    authorPerson: '',
  },
];

export const appInfo: AppInfo = {
  version: '0.1.0',
  dbPath: '/home/me/.local/share/workdesk/workdesk.db',
  mcp: { command: '/opt/Workdesk App/workdesk-mcp', args: ['--db', '/home/me/My Data/workdesk.db'] },
  platform: 'linux',
};

export const SERVER = 'https://workdesk.thuongnm.info.vn';

export const signedOut: AccountStatus = { signedIn: false, user: null, serverUrl: SERVER, profile: 'local', rememberSignIn: true };

export const user = { id: 'u1', email: 'tram@example.com', name: 'Đặng Thuỳ Trâm', avatar: '', avatarCustom: false };

export const signedIn: AccountStatus = { signedIn: true, user, serverUrl: SERVER, profile: 'account', rememberSignIn: true };

export const syncDisabled: SyncStatus = { state: 'disabled', lastSyncAt: null, pending: 0, lastError: null, lastErrorCode: null };

export const syncIdle = (lastSyncAt = Date.now()): SyncStatus => ({ state: 'idle', lastSyncAt, pending: 0, lastError: null, lastErrorCode: null });

const minutesAgo = (n: number) => Date.now() - n * 60_000;

/** Live notes in list order: the pinned one first, then most recently edited. */
export const notes: Note[] = [
  {
    id: 'n1',
    title: 'Họp tuần',
    body: '# Họp tuần\n\n## Việc cần làm\n- [x] Chốt **bản phát hành** 0.2\n- [ ] Gửi [biên bản](https://example.com/minutes)',
    pinned: true,
    createdAt: minutesAgo(600),
    updatedAt: minutesAgo(300),
    deleted: false,
  },
  {
    id: 'n2',
    title: 'Release checklist',
    body: 'Run `pnpm ui:check` before tagging.',
    pinned: false,
    createdAt: minutesAgo(120),
    updatedAt: minutesAgo(5),
    deleted: false,
  },
  {
    id: 'n3',
    title: 'Ý tưởng',
    body: '',
    pinned: false,
    createdAt: minutesAgo(3000),
    updatedAt: minutesAgo(2000),
    deleted: false,
  },
];

export const trashedNote: Note = {
  id: 'n9',
  title: 'Old draft',
  body: 'Something *old*.',
  pinned: false,
  createdAt: minutesAgo(9000),
  updatedAt: minutesAgo(60),
  deleted: true,
};

// Projects (shared boards). `user` (u1, Trâm) owns "Website relaunch" and edits "Nhóm thiết kế".
const member = (userId: string, name: string, email: string, role: ProjectMember['role'], joinedAt = 1): ProjectMember => ({
  userId,
  name,
  email,
  role,
  joinedAt,
  personId: `person-${userId}`,
});

/** The personal board of the local profile (never synced). */
export const localBoard: Project = {
  id: 'w-local',
  name: 'Personal',
  code: '',
  icon: '',
  personal: true,
  role: 'owner',
  personId: '',
  ownerId: '',
  members: [],
  invites: [],
  registered: false,
  current: true,
};

/** The personal board of the signed-in account. */
export const personalBoard: Project = { ...localBoard, id: 'w-me', ownerId: 'u1', registered: true };

export const ownedProject: Project = {
  id: 'w-web',
  name: 'Website relaunch',
  code: 'WEB',
  icon: `emoji:${String.fromCodePoint(0x1f680)}`,
  personal: false,
  role: 'owner',
  personId: 'person-u1',
  ownerId: 'u1',
  members: [member('u1', user.name, user.email, 'owner'), member('u2', 'Nguyễn Văn An', 'an@example.com', 'manager', 2)],
  invites: [{ email: 'lan@example.com', invitedAt: Date.now() - 2 * 86_400_000, role: 'manager' }],
  registered: true,
  current: false,
};

export const sharedProject: Project = {
  id: 'w-design',
  name: 'Nhóm thiết kế',
  code: 'DSN',
  icon: '',
  personal: false,
  role: 'manager',
  personId: 'person-u1',
  ownerId: 'u9',
  members: [member('u9', 'Phạm Thu Hà', 'ha@example.com', 'owner'), member('u1', user.name, user.email, 'manager', 3)],
  invites: [],
  registered: true,
  current: false,
};

export const invitation: Invitation = {
  projectId: 'w-q1',
  projectName: 'Kế hoạch Q1',
  invitedByName: 'Phạm Thu Hà',
  invitedByEmail: 'ha@example.com',
  invitedAt: Date.now() - 3_600_000,
  role: 'manager',
};

/** The boards of the signed-in account, `current` on the one with that id. */
export const accountBoards = (current = personalBoard.id): Project[] =>
  [personalBoard, ownedProject, sharedProject].map((p) => ({ ...p, current: p.id === current }));

/** Task k3 of "Website relaunch" assigned to the signed-in user, unread. */
export const assigned: GeneralNotification = {
  id: '41',
  kind: 'taskAssigned',
  projectId: 'w-web',
  projectName: 'Website relaunch',
  taskId: 'k3',
  taskTitle: 'Kéo thả thẻ',
  taskAvailable: true,
  role: '',
  actorName: 'Nguyễn Văn An',
  createdAt: Date.now() - 5 * 60_000,
  read: false,
};

export const roleChanged: GeneralNotification = {
  ...assigned,
  id: '40',
  kind: 'roleChanged',
  projectId: 'w-design',
  projectName: 'Nhóm thiết kế',
  taskId: '',
  taskTitle: '',
  taskAvailable: false,
  role: 'manager',
  actorName: 'Phạm Thu Hà',
  createdAt: Date.now() - 2 * 3_600_000,
};

/** The defaults of a fresh install. */
export const background: BackgroundSettings = {
  runInBackground: true,
  autostart: false,
  autostartAvailable: true,
  notifyGeneral: true,
  notifyInvitations: true,
  notifyDue: true,
};
