// DEV-ONLY in-memory stand-in for the Rust side, used when the UI runs in a plain browser (`pnpm dev` without
// Tauri) so the design can be looked at. Loaded by main.tsx behind `import.meta.env.DEV && !__TAURI_INTERNALS__`,
// so it is never part of a production build nor active inside the Tauri app.
import { mockIPC } from '@tauri-apps/api/mocks';
import { emit } from '@tauri-apps/api/event';
import {
  DEFAULT_SERVER_URL,
  PROFILE_CHANGED_EVENT,
  SYNC_STATUS_EVENT,
  type AccountStatus,
  type AccountUser,
  type Color,
  type Column,
  type NewNote,
  type NewTask,
  type Note,
  type NoteFilter,
  type NotePatch,
  type Person,
  type Position,
  type SignInResult,
  type SyncStatus,
  type Task,
  type TaskFilter,
  type TaskPatch,
  type TaskType,
} from '@/lib/api';

let seq = 100;
const id = (p: string) => `${p}${++seq}`;
const now = () => Date.now();

const columns: Omit<Column, 'taskCount'>[] = [
  ['Pending', 'pencil'],
  ['Inprocess', 'blue'],
  ['Waiting confirm', 'yellow'],
  ['Done', 'green'],
  ['Blocking', 'red'],
].map(([name, color], i) => ({ id: `c${i + 1}`, name, color: color as Color, sortKey: String(i), createdAt: now(), updatedAt: now() }));

const types: TaskType[] = [
  { id: 't1', name: 'Bug', color: 'pink', sortKey: '0' },
  { id: 't2', name: 'Feature', color: 'blue', sortKey: '1' },
  { id: 't3', name: 'Họp', color: 'orange', sortKey: '2' },
  { id: 't4', name: 'Docs', color: 'green', sortKey: '3' },
];
const people: Person[] = [
  { id: 'p1', name: 'Đặng Thuỳ Trâm' },
  { id: 'p2', name: 'Nguyễn Văn An' },
  { id: 'p3', name: 'Claude' },
];

interface Row extends Omit<Task, 'columnName' | 'typeName' | 'typeColor' | 'assignees'> {
  assigneeIds: string[];
}
const rows: Row[] = [];
const add = (title: string, col: string, typeId: string | null, source: string, assigneeIds: string[], description = '') =>
  rows.push({ id: id('task'), title, columnId: col, typeId, source, description, assigneeIds, sortKey: '', createdAt: now(), updatedAt: now(), deleted: false });

add('Sửa lỗi hiển thị tiếng Việt trong ô tìm kiếm', 'c1', 't1', 'https://github.com/example/workdesk/issues/12', ['p1'],
  '## Mô tả\nKhi gõ **"Đặng Thuỳ Trâm ưỡn ẹo ở Huế"** thì kết quả không khớp.\n\n- [x] Tái hiện lỗi\n- [ ] Viết test\n- [ ] Sửa `normalize()`\n\nXem thêm https://unicode.org/reports/tr15/');
add('Viết tài liệu cài đặt MCP', 'c1', 't4', 'Họp tuần', ['p3']);
add('Prepare Q1 planning notes', 'c1', null, '', []);
add('Kéo thả thẻ giữa các cột', 'c2', 't2', 'https://linear.app/example/issue/WD-7', ['p1', 'p2']);
add('Review pull request #42 — hand-drawn borders', 'c2', 't2', 'github.com', ['p2', 'p3', 'p1', 'p3']);
add('Họp với khách hàng về bản phát hành 0.2', 'c3', 't3', 'Email từ chị Lan', ['p2']);
add('Chọn font viết tay hỗ trợ tiếng Việt', 'c4', 't4', '', ['p1']);
add('Bảng màu tương phản ≥ 4.5:1', 'c4', null, 'DESIGN.md', []);
add('Chờ chứng chỉ ký mã cho Windows', 'c5', 't1', 'https://learn.microsoft.com/', ['p2']);

const trash: Row[] = [];
const settings = new Map<string, string>();

// Notes: Vietnamese and English, headings, task lists, code, links; one pinned, one in the trash.
const MIN = 60_000;
const DAY = 24 * 60 * MIN;
const note = (title: string, body: string, ago: number, pinned = false): Note => ({
  id: id('note'), title, body, pinned, createdAt: now() - ago - 3 * DAY, updatedAt: now() - ago, deleted: false,
});
const notes: Note[] = [
  note('Họp tuần — 2/12', `Có mặt: chị Lan, An, Trâm. Claude ghi chú.

## Đã chốt
- Bản phát hành **0.2** gồm *Ghi chú* và đồng bộ.
- Font viết tay giữ nguyên (Patrick Hand có đủ dấu tiếng Việt).

## Việc cần làm
- [x] Gửi biên bản cho khách hàng
- [ ] An: kiểm tra chữ ký mã cho Windows
- [ ] Trâm: viết hướng dẫn cài MCP
- [ ] Hẹn buổi demo với chị Lan

> "Làm ít nhưng làm cho tử tế." — chị Lan

Xem thêm [bảng công việc](https://linear.app/example/project/workdesk) và biên bản cũ ở https://example.com/hop-tuan.`, 2 * MIN, true),
  note('Release checklist 0.2', `## Before tagging

1. \`pnpm ui:check\` is green (typecheck, lint, design lint, tests)
2. \`cargo test --workspace\`
3. Bump the version in **three** places:
   - \`package.json\`
   - \`Cargo.toml\` (workspace)
   - \`tauri.conf.json\`

\`\`\`bash
git tag -s v0.2.0 -m "Workdesk 0.2.0"
git push origin v0.2.0
\`\`\`

## After
- [ ] Check the updater picks it up (\`latest.json\`)
- [ ] Write the release notes in docs/release-notes`, 47 * MIN),
  note('Ý tưởng cho Workdesk', `Một vài ý tưởng, chưa sắp xếp:

- Ghi chú có thể **ghim** lên đầu danh sách
- Kéo một ghi chú vào thẻ công việc để đính kèm
- Tìm kiếm không dấu: gõ "hop tuan" vẫn ra "Họp tuần"
- Chế độ tối giống trang giấy dưới đèn bàn

| Ý tưởng | Độ khó | Ưu tiên |
|---|---|---|
| Ghim | dễ | cao |
| Đính kèm | vừa | trung bình |
| Lịch | khó | thấp |`, DAY + 3 * 60 * MIN),
  note('MCP setup for Claude', `# MCP setup

Claude can read and edit these notes through the built-in MCP server.

\`\`\`json
{
  "mcpServers": {
    "workdesk": { "command": "workdesk", "args": ["--mcp"] }
  }
}
\`\`\`

Try asking: *"Add a note with the decisions from today's meeting."*

Docs: https://modelcontextprotocol.io`, 5 * DAY),
  note('Reading list', `- [Designing Data-Intensive Applications](https://dataintensive.net/)
- [The Elements of Typographic Style](https://en.wikipedia.org/wiki/The_Elements_of_Typographic_Style)
- *Bullet Journal Method* — Ryder Carroll
- ~~Clean Code~~ (đọc rồi)`, 40 * DAY),
];
const noteTrash: Note[] = [
  { ...note('Kế hoạch Q3 (bản nháp cũ)', '## Kế hoạch Q3\n\nBản nháp này đã được thay bằng ghi chú họp tuần.\n\n- [ ] Mục tiêu 1\n- [ ] Mục tiêu 2', 6 * DAY), deleted: true },
];
/** Case- and accent-insensitive ("hop tuan" finds "Họp tuần"). */
const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').toLowerCase();
const listNotes = () => [...notes].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt);
const findNote = (key: string) => {
  const n = notes.find((x) => x.id === key);
  if (!n) throw err('not_found', 'No note with that id.');
  return n;
};
const NOTE_LIMIT = 1024 * 1024;
const checkBody = (body: string) => {
  if (new TextEncoder().encode(body).length > NOTE_LIMIT) throw err('invalid', 'A note can hold up to 1 MB of text. Split it into smaller notes.');
};

const view = (r: Row): Task => {
  const t = types.find((x) => x.id === r.typeId);
  const { assigneeIds, ...rest } = r;
  return {
    ...rest,
    columnName: columns.find((c) => c.id === r.columnId)?.name ?? '',
    typeName: t?.name ?? null,
    typeColor: t?.color ?? null,
    assignees: assigneeIds.map((pid) => people.find((p) => p.id === pid)!).filter(Boolean),
  };
};
const colView = (c: Omit<Column, 'taskCount'>): Column => ({ ...c, taskCount: rows.filter((r) => r.columnId === c.id).length });
const err = (code: string, message: string) => ({ code, message });
const findCol = (key: string) => columns.find((c) => c.id === key || c.name.toLowerCase() === key.toLowerCase());
const findType = (key: string) => types.find((t) => t.id === key || t.name.toLowerCase() === key.toLowerCase());
const personIds = (names: string[]) =>
  names.map((n) => {
    let p = people.find((x) => x.id === n || x.name.toLowerCase() === n.toLowerCase());
    if (!p) people.push((p = { id: id('p'), name: n }));
    return p.id;
  });

/** Board order: by column order, then the order of `rows`. */
const ordered = () => columns.flatMap((c) => rows.filter((r) => r.columnId === c.id));

function place<T extends { id: string }>(list: T[], item: T, pos: Position | undefined, sameGroup: (x: T) => boolean) {
  const i0 = list.indexOf(item);
  if (i0 >= 0) list.splice(i0, 1);
  const group = list.filter(sameGroup);
  let at: number;
  switch (pos?.kind) {
    case 'top':
      at = group.length ? list.indexOf(group[0]) : list.length;
      break;
    case 'before':
      at = list.findIndex((x) => x.id === pos.value);
      break;
    case 'after':
      at = list.findIndex((x) => x.id === pos.value) + 1;
      break;
    case 'index':
      at = group[pos.value] ? list.indexOf(group[pos.value]) : list.length;
      break;
    default:
      at = group.length ? list.indexOf(group[group.length - 1]) + 1 : list.length;
  }
  list.splice(at < 0 ? list.length : at, 0, item);
}

type Args = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

// Account & sync: a pretend Google sign-in that "finishes in the browser" after 2 s. Both profiles show the same
// in-memory board; the first sign-in asks about copying the local data, later ones don't.
const account = { user: null as AccountUser | null, serverUrl: DEFAULT_SERVER_URL, known: false, lastSyncAt: null as number | null };
let signInWait: { timer: ReturnType<typeof setTimeout>; reject: (e: unknown) => void } | null = null;
const accountStatus = (): AccountStatus => ({
  signedIn: !!account.user,
  user: account.user,
  serverUrl: account.serverUrl,
  profile: account.user ? 'account' : 'local',
  rememberSignIn: true,
});
const syncStatus = (state?: SyncStatus['state']): SyncStatus => ({
  state: state ?? (account.user ? 'idle' : 'disabled'),
  lastSyncAt: account.user ? account.lastSyncAt : null,
  pending: 0,
  lastError: null,
  lastErrorCode: null,
});
const switchProfile = (user: AccountUser | null) => {
  account.user = user;
  account.lastSyncAt = user ? now() : null;
  void emit(PROFILE_CHANGED_EVENT);
  void emit(SYNC_STATUS_EVENT, syncStatus());
};

function handleAccount(cmd: string, a: Args): unknown {
  switch (cmd) {
    case 'account_status':
      return accountStatus();
    case 'account_providers':
      if (!/^https?:\/\/[^\s/]+/.test(a.serverUrl)) throw err('invalid', 'That is not a server address.');
      return ['google'];
    case 'account_sign_in_google':
      return new Promise<SignInResult>((resolve, reject) => {
        account.serverUrl = a.serverUrl;
        const user = { id: 'u1', email: 'tram@example.com', name: 'Đặng Thuỳ Trâm' };
        const timer = setTimeout(() => {
          signInWait = null;
          if (!account.known && (rows.length > 0 || notes.length > 0)) {
            resolve({
              kind: 'askImport',
              user,
              localSummary: { tasks: rows.length, notes: notes.length, columns: columns.length, types: types.length, people: people.length },
            });
          } else {
            account.known = true;
            switchProfile(user);
            resolve({ kind: 'signedIn', status: accountStatus() });
          }
        }, 2000);
        signInWait = { timer, reject };
      });
    case 'account_cancel_sign_in':
      if (signInWait) {
        clearTimeout(signInWait.timer);
        signInWait.reject(err('cancelled', 'Sign-in was cancelled.'));
        signInWait = null;
      }
      return null;
    case 'account_finish_sign_in':
      account.known = true;
      switchProfile({ id: 'u1', email: 'tram@example.com', name: 'Đặng Thuỳ Trâm' });
      return accountStatus();
    case 'account_sign_out':
      switchProfile(null);
      return accountStatus();
    case 'sync_status':
      return syncStatus();
    case 'sync_now':
      if (account.user) {
        void emit(SYNC_STATUS_EVENT, syncStatus('syncing'));
        setTimeout(() => {
          account.lastSyncAt = now();
          void emit(SYNC_STATUS_EVENT, syncStatus());
        }, 800);
      }
      return null;
    default:
      throw err('invalid', `Mock backend: unknown command ${cmd}`);
  }
}

function handle(cmd: string, a: Args): unknown {
  if (cmd.startsWith('account_') || cmd.startsWith('sync_')) return handleAccount(cmd, a);
  switch (cmd) {
    case 'board_list_columns':
      return columns.map(colView);
    case 'board_list_tasks': {
      const f = a.filter as TaskFilter;
      const q = f.text?.toLowerCase();
      return ordered()
        .filter((r) => !f.taskType || r.typeId === f.taskType)
        .filter((r) => !f.assignee || r.assigneeIds.includes(f.assignee))
        .filter((r) => !q || r.title.toLowerCase().includes(q) || r.description.toLowerCase().includes(q))
        .map(view);
    }
    case 'board_get_task': {
      const r = rows.find((x) => x.id === a.task) ?? trash.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      return view(r);
    }
    case 'board_create_task': {
      const input = a.input as NewTask;
      if (!input.title?.trim()) throw err('invalid', 'A task needs a title.');
      const col = findCol(input.column ?? 'Pending') ?? columns[0];
      const r: Row = {
        id: id('task'), title: input.title.trim(), columnId: col.id, typeId: input.taskType ? (findType(input.taskType)?.id ?? null) : null,
        source: input.source ?? '', description: input.description ?? '', assigneeIds: personIds(input.assignees ?? []),
        sortKey: '', createdAt: now(), updatedAt: now(), deleted: false,
      };
      place(rows, r, input.position ?? { kind: 'top' }, (x) => x.columnId === col.id);
      return view(r);
    }
    case 'board_update_task': {
      const r = rows.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      const p = a.patch as TaskPatch;
      if (p.title !== undefined) r.title = p.title;
      if (p.taskType !== undefined) r.typeId = p.taskType ? (findType(p.taskType)?.id ?? null) : null;
      if (p.source !== undefined) r.source = p.source;
      if (p.description !== undefined) r.description = p.description;
      if (p.assignees) r.assigneeIds = personIds(p.assignees);
      r.updatedAt = now();
      return view(r);
    }
    case 'board_move_task': {
      const r = rows.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      if (a.column) r.columnId = findCol(a.column)!.id;
      place(rows, r, a.position, (x) => x.columnId === r.columnId && x !== r);
      return view(r);
    }
    case 'board_delete_task': {
      const i = rows.findIndex((x) => x.id === a.task);
      const [r] = rows.splice(i, 1);
      r.deleted = true;
      trash.unshift(r);
      return view(r);
    }
    case 'board_restore_task': {
      const i = trash.findIndex((x) => x.id === a.task);
      const [r] = trash.splice(i, 1);
      r.deleted = false;
      rows.push(r);
      return view(r);
    }
    case 'board_purge_task':
      trash.splice(trash.findIndex((x) => x.id === a.task), 1);
      return null;
    case 'board_list_trash':
      return trash.map(view);
    case 'board_empty_trash': {
      const n = trash.length;
      trash.length = 0;
      return n;
    }
    case 'board_create_column': {
      const c = { id: id('c'), name: a.name, color: (a.color ?? 'pencil') as Color, sortKey: '', createdAt: now(), updatedAt: now() };
      place(columns, c, a.position ?? { kind: 'bottom' }, () => true);
      return colView(c);
    }
    case 'board_rename_column': {
      const c = findCol(a.column)!;
      c.name = a.name;
      return colView(c);
    }
    case 'board_set_column_color': {
      const c = findCol(a.column)!;
      c.color = a.color;
      return colView(c);
    }
    case 'board_move_column': {
      const c = findCol(a.column)!;
      place(columns, c, a.position, () => true);
      return colView(c);
    }
    case 'board_delete_column': {
      const c = findCol(a.column)!;
      const has = rows.filter((r) => r.columnId === c.id);
      if (has.length && !a.moveTasksTo) throw err('column_not_empty', `“${c.name}” still has ${has.length} tasks. Choose a column to move them to.`);
      const to = a.moveTasksTo ? findCol(a.moveTasksTo)! : null;
      has.forEach((r) => (r.columnId = to!.id));
      columns.splice(columns.indexOf(c), 1);
      return null;
    }
    case 'notes_list': {
      const f = a.filter as NoteFilter;
      const words = fold(f.text ?? '').split(/\s+/).filter(Boolean);
      const hits = listNotes().filter((n) => words.every((w) => fold(`${n.title}\n${n.body}`).includes(w)));
      return f.limit ? hits.slice(0, f.limit) : hits;
    }
    case 'notes_get': {
      const n = notes.find((x) => x.id === a.note) ?? noteTrash.find((x) => x.id === a.note);
      if (!n) throw err('not_found', 'No note with that id.');
      return n;
    }
    case 'notes_create': {
      const input = a.input as NewNote;
      checkBody(input.body ?? '');
      const n = note(input.title?.trim() || 'Untitled', input.body ?? '', 0, !!input.pinned);
      notes.push(n);
      return n;
    }
    case 'notes_update': {
      const n = findNote(a.note);
      const p = a.patch as NotePatch;
      if (p.title !== undefined && !p.title.trim()) throw err('invalid', 'A note needs a title.');
      if (p.body !== undefined) checkBody(p.body);
      if (p.title !== undefined) n.title = p.title.trim();
      if (p.body !== undefined) n.body = p.body;
      if (p.pinned !== undefined) n.pinned = p.pinned;
      if (p.title !== undefined || p.body !== undefined) n.updatedAt = now();
      return n;
    }
    case 'notes_delete': {
      const n = findNote(a.note);
      notes.splice(notes.indexOf(n), 1);
      n.deleted = true;
      noteTrash.unshift(n);
      return n;
    }
    case 'notes_restore': {
      const i = noteTrash.findIndex((x) => x.id === a.note);
      if (i < 0) throw err('not_found', 'No note with that id in the trash.');
      const [n] = noteTrash.splice(i, 1);
      n.deleted = false;
      notes.push(n);
      return n;
    }
    case 'notes_purge': {
      const i = noteTrash.findIndex((x) => x.id === a.note);
      if (i < 0) throw err('not_found', 'Only notes in the trash can be deleted for good.');
      noteTrash.splice(i, 1);
      return null;
    }
    case 'notes_list_trash':
      return noteTrash;
    case 'notes_empty_trash': {
      const n = noteTrash.length;
      noteTrash.length = 0;
      return n;
    }
    case 'notes_export':
    case 'notes_import':
      throw err('invalid', 'Files need the desktop app.');
    case 'board_list_types':
      return types;
    case 'board_create_type': {
      const t = { id: id('t'), name: a.name, color: (a.color ?? 'yellow') as Color, sortKey: '' };
      types.push(t);
      return t;
    }
    case 'board_update_type': {
      const t = findType(a.taskType)!;
      if (a.name) t.name = a.name;
      if (a.color) t.color = a.color;
      return t;
    }
    case 'board_delete_type': {
      const t = findType(a.taskType)!;
      const affected = rows.filter((r) => r.typeId === t.id);
      affected.forEach((r) => (r.typeId = null));
      types.splice(types.indexOf(t), 1);
      return affected.length;
    }
    case 'board_list_people':
      return people;
    case 'board_list_sources':
      return [...new Set(rows.map((r) => r.source).filter(Boolean))];
    case 'search':
      return [];
    case 'settings_get':
      return settings.get(a.key) ?? null;
    case 'settings_set':
      settings.set(a.key, a.value);
      return null;
    case 'app_info':
      return {
        version: '0.1.0',
        dbPath: '/home/me/.local/share/workdesk/workdesk.db',
        mcp: { command: '/opt/Workdesk App/workdesk-mcp', args: ['--db', '/home/me/.local/share/workdesk/workdesk.db'] },
        platform: 'linux',
      };
    case 'update_support':
      return { supported: false, currentVersion: '0.1.0', reason: "Development builds don't update themselves. Install a release build to get updates." };
    case 'plugin:opener|open_url':
      window.open(a.url, '_blank', 'noopener');
      return null;
    default:
      throw err('invalid', `Mock backend: unknown command ${cmd}`);
  }
}

/** `?mock=error|empty|slow` previews the designed error, empty and loading states. */
const scenario = new URLSearchParams(location.search).get('mock');
if (scenario === 'empty') {
  columns.length = 0;
  rows.length = 0;
  notes.length = 0;
  noteTrash.length = 0;
}

export function installMockBackend() {
  mockIPC(
    async (cmd, payload) => {
      if (scenario === 'slow') await new Promise((r) => setTimeout(r, 4000));
      if (scenario === 'error' && (cmd.startsWith('board_list') || cmd.startsWith('notes_list'))) {
        throw err('storage', 'The database file is locked by another program. Close it and try again.');
      }
      // Copy results so the UI never shares objects with the "database".
      return structuredClone(await handle(cmd, (payload ?? {}) as Args));
    },
    { shouldMockEvents: true },
  );
  console.info('[workdesk] Running with the in-memory mock backend (browser preview).');
}
