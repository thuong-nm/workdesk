import type { AccountStatus, AppInfo, Column, Person, SyncStatus, Task, TaskType } from '@/lib/api';

export const columns: Column[] = [
  { id: 'c1', name: 'Pending', color: 'pencil', sortKey: 'a', taskCount: 2, createdAt: 1, updatedAt: 1 },
  { id: 'c2', name: 'Inprocess', color: 'blue', sortKey: 'b', taskCount: 1, createdAt: 1, updatedAt: 1 },
  { id: 'c3', name: 'Done', color: 'green', sortKey: 'c', taskCount: 0, createdAt: 1, updatedAt: 1 },
];

export const types: TaskType[] = [
  { id: 't1', name: 'Bug', color: 'pink', sortKey: 'a' },
  { id: 't2', name: 'Họp', color: 'orange', sortKey: 'b' },
];

export const people: Person[] = [
  { id: 'p1', name: 'Đặng Thuỳ Trâm' },
  { id: 'p2', name: 'Nguyễn Văn An' },
];

const base = { description: '', sortKey: 'a', createdAt: 1_700_000_000_000, updatedAt: 1_700_000_000_000, deleted: false };

export const tasks: Task[] = [
  {
    ...base,
    id: 'k1',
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

export const appInfo: AppInfo = {
  version: '0.1.0',
  dbPath: '/home/me/.local/share/workdesk/workdesk.db',
  mcp: { command: '/opt/Workdesk App/workdesk-mcp', args: ['--db', '/home/me/My Data/workdesk.db'] },
  platform: 'linux',
};

export const SERVER = 'https://workdesk.thuongnm.info.vn';

export const signedOut: AccountStatus = { signedIn: false, user: null, serverUrl: SERVER, profile: 'local', rememberSignIn: true };

export const user = { id: 'u1', email: 'tram@example.com', name: 'Đặng Thuỳ Trâm' };

export const signedIn: AccountStatus = { signedIn: true, user, serverUrl: SERVER, profile: 'account', rememberSignIn: true };

export const syncDisabled: SyncStatus = { state: 'disabled', lastSyncAt: null, pending: 0, lastError: null, lastErrorCode: null };

export const syncIdle = (lastSyncAt = Date.now()): SyncStatus => ({ state: 'idle', lastSyncAt, pending: 0, lastError: null, lastErrorCode: null });
