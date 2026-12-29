// DEV-ONLY in-memory stand-in for the Rust side, used when the UI runs in a plain browser (`pnpm dev` without
// Tauri) so the design can be looked at. Loaded by main.tsx behind `import.meta.env.DEV && !__TAURI_INTERNALS__`,
// so it is never part of a production build nor active inside the Tauri app.
import { mockIPC } from '@tauri-apps/api/mocks';
import { emit } from '@tauri-apps/api/event';
import {
  DATA_CHANGED_EVENT,
  DEFAULT_SERVER_URL,
  NOTIFICATION_OPEN_EVENT,
  PROFILE_CHANGED_EVENT,
  PROJECTS_CHANGED_EVENT,
  SYNC_STATUS_EVENT,
  type AccountStatus,
  type AccountUser,
  type Activity,
  type ActivityEvent,
  type ActivityQuery,
  type BoardActivity,
  type AppliedChanges,
  type BackgroundChanges,
  type BackgroundSettings,
  type Color,
  type Column,
  type Drawing,
  type DrawingElement,
  type DrawingFilter,
  type DrawingPatch,
  type ElementChanges,
  type ElementInput,
  type Field,
  type FieldChanges,
  type GeneralNotification,
  type Invitation,
  type FieldValue,
  type NewDrawing,
  type NewField,
  type NewNote,
  type NewTask,
  type Note,
  type NoteFilter,
  type NotePatch,
  type NotificationOpen,
  type Person,
  type Position,
  type Priority,
  type Project,
  type ProjectChanges,
  type ProjectInvite,
  type ProjectMember,
  type ProjectsState,
  type SearchHit,
  type SearchKind,
  type SignInResult,
  type SyncStatus,
  type Task,
  type TaskFilter,
  type TaskPatch,
  type TaskType,
  type TaskUpdate,
} from '@/lib/api';

/**
 * `?mock=error|empty|slow` previews the designed error, empty and loading states; `signedin` starts signed in (with
 * projects, an invitation and two general notifications); `offline` makes the projects' server calls fail like they do without a network;
 * `many` fills Done with 45 more tasks (a long column draws its first 20, then more as it is scrolled).
 * `&update` (with any of them) makes the first automatic update check find a new version, ready to install.
 */
const scenario = new URLSearchParams(location.search).get('mock');
const updateReady = new URLSearchParams(location.search).has('update');
/** `?link=<project id>`: the preview starts as if a workdesk://project link had opened it (`app_take_open_request`). */
let linkOnce: string | null = new URLSearchParams(location.search).get('link');
/** The version the preview pretends to be (its release notes show in the notification bell). */
const VERSION = '0.1.1';

let seq = 100;
const id = (p: string) => `${p}${++seq}`;
const now = () => Date.now();

let columns: Omit<Column, 'taskCount'>[] = [
  ['Pending', 'pencil'],
  ['Inprocess', 'blue'],
  ['Waiting confirm', 'yellow'],
  ['Done', 'green'],
  ['Blocking', 'red'],
].map(([name, color], i) => ({
  id: `c${i + 1}`, name, color: color as Color, sortKey: String(i), done: name === 'Done', createdAt: now(), updatedAt: now(),
}));

let types: TaskType[] = [
  { id: 't1', name: 'Bug', color: 'pink', sortKey: '0' },
  { id: 't2', name: 'Feature', color: 'blue', sortKey: '1' },
  { id: 't3', name: 'Họp', color: 'orange', sortKey: '2' },
  { id: 't4', name: 'Docs', color: 'green', sortKey: '3' },
];
let people: Person[] = [
  { id: 'p1', name: 'Đặng Thuỳ Trâm' },
  { id: 'p2', name: 'Nguyễn Văn An' },
  { id: 'p3', name: 'Claude' },
];

interface Row extends Omit<Task, 'columnName' | 'typeName' | 'typeColor' | 'assignees' | 'projectId' | 'code'> {
  assigneeIds: string[];
}
let rows: Row[] = [];
let trash: Row[] = [];
/** Pictures of the mock accounts (tiny PNGs), as the server keeps them (DECISIONS D121). */
const AVATARS: Record<string, string> = {
  u1: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAb0lEQVR42u3VsRGAMAxDUU1CzRBMxHQMwQBZgz4DhB4sK7lQoTvX/3UyrnP/9GDAgIG/ANu6RDcBIHXFSIBaDuUGAbHODUypE8OAAQMEuEemqx6NEvjA6fVo+JAuqF5Xgecgi/VXAwMPoOs9GEiBBpZZ3sc80KQzAAAAAElFTkSuQmCC',
  u2: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAbUlEQVR42u3VsRGAMAxDUU2SmhkZhCHYgEXSs0nowbKSC1V05/q/TsZ+1l8PBgwYWAUoZYtuAkDqipEA93UoNwiIdW5gSp0YBgwYIMAzMl31aJTAB06vR8OHdEH1ugq8B1msfxoYeABd78FACjRgl0dgMZbaSAAAAABJRU5ErkJggg==',
  u9: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAb0lEQVR42u3VsRGAMAxDUY3DEAzGONSUTJEJGCMzhB4sK7lQoTvX/3Uyzmv/9GDAgIG/ANu6RDcBIHXFSIBaDuUGAbHODUypE8OAAQMEuEemqx6NEvjA6fVo+JAuqF5Xgecgi/VXAwMPoOs9GEiBBviZJ2GzlkvYAAAAAElFTkSuQmCC',
};
/** A project's tasks are being seeded (their creator is a member's person, D122). */
let seedingProject = false;
/** The next number on the current board (D119): one above the highest, trashed tasks included. */
const nextNumber = () => Math.max(0, ...rows.map((r) => r.number ?? 0), ...trash.map((r) => r.number ?? 0)) + 1;
const MIN = 60_000;
const DAY = 24 * 60 * MIN;
/** A calendar day `days` from today, "YYYY-MM-DD" (local). */
const dayFromToday = (days: number) => {
  const d = new Date(now() + days * DAY);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
};
interface Extra {
  description?: string;
  startDate?: string;
  dueDate?: string;
  priority?: Priority;
  values?: Record<string, FieldValue>;
  /** Markdown: the task as its source has it (D120). */
  sourceDetail?: string;
  /** Created / updated that long ago. */
  ago?: number;
}
const add = (title: string, col: string, typeId: string | null, source: string, assigneeIds: string[], x: Extra = {}) =>
  rows.push({
    id: id('task'), title, columnId: col, typeId, source, description: x.description ?? '', assigneeIds, sortKey: '',
    startDate: x.startDate ?? null, dueDate: x.dueDate ?? null, priority: x.priority ?? null, values: x.values ?? {},
    createdAt: now() - (x.ago ?? 0) - DAY, updatedAt: now() - (x.ago ?? 0), deleted: false,
    number: nextNumber(), sourceDetail: x.sourceDetail ?? '', createdBy: 'Đặng Thuỳ Trâm', createdByPerson: seedingProject ? 'person-u1' : '',
  });

add('Sửa lỗi hiển thị tiếng Việt trong ô tìm kiếm', 'c1', 't1', 'https://github.com/example/workdesk/issues/12', ['p1'], {
  sourceDetail: '## Issue #12: Search ignores Vietnamese accents\n\n**Reported by** chị Lan · **Labels** `bug`, `i18n`\n\nTyping *Huế* in the search box finds nothing, while *Hue* finds the task.\n\n### Steps\n1. Create a task titled “Họp ở Huế”.\n2. Search for “Huế” typed with Unikey (NFD).\n\n### Expected\nThe task is found.',
  priority: 'urgent', startDate: dayFromToday(-2), dueDate: dayFromToday(3), ago: 20 * MIN,
  values: { f1: 'o1', f2: 3, f3: ['o4', 'o5'], f4: true, f5: 'https://unicode.org/reports/tr15/' }, description: '## Mô tả\nKhi gõ **"Đặng Thuỳ Trâm ưỡn ẹo ở Huế"** thì kết quả không khớp.\n\n- [x] Tái hiện lỗi\n- [ ] Viết test\n- [ ] Sửa `normalize()`\n\nXem thêm https://unicode.org/reports/tr15/' });
add('Viết tài liệu cài đặt MCP', 'c1', 't4', 'Họp tuần', ['p3'], { dueDate: dayFromToday(9), priority: 'medium', ago: 3 * DAY });
add('Prepare Q1 planning notes', 'c1', null, '', [], { ago: 2 * 60 * MIN });
add('Kéo thả thẻ giữa các cột', 'c2', 't2', 'https://linear.app/example/issue/WD-7', ['p1', 'p2'], {
  priority: 'high', dueDate: dayFromToday(1), ago: 5 * MIN, values: { f1: 'o2', f2: 5, f3: ['o4'], f7: 'Chị Lan' },
});
add('Review pull request #42 — hand-drawn borders', 'c2', 't2', 'github.com', ['p2', 'p3', 'p1', 'p3'], { ago: DAY });
add('Họp với khách hàng về bản phát hành 0.2', 'c3', 't3', 'Email từ chị Lan', ['p2'], {
  dueDate: dayFromToday(40), ago: 4 * DAY, values: { f1: 'o3', f6: dayFromToday(30) },
});
add('Chọn font viết tay hỗ trợ tiếng Việt', 'c4', 't4', '', ['p1'], { ago: 6 * DAY });
add('Bảng màu tương phản ≥ 4.5:1', 'c4', null, 'DESIGN.md', [], { ago: 7 * DAY });
add('Chờ chứng chỉ ký mã cho Windows', 'c5', 't1', 'https://learn.microsoft.com/', ['p2'], { dueDate: dayFromToday(-1), priority: 'low', ago: 2 * DAY });
if (scenario === 'many') {
  for (let i = 1; i <= 45; i++) add(`Việc đã xong số ${i}`, 'c4', i % 3 ? null : 't4', '', i % 4 ? [] : ['p1'], { ago: 8 * DAY + i * 60 * MIN });
}

// Custom fields (like Notion properties). Values live on the rows; a deleted field keeps them.
const field = (fid: string, name: string, kind: Field['kind'], showOnCard: boolean, options: Field['options'] = []): Field => ({
  id: fid, name, kind, options, showOnCard, sortKey: fid, deleted: false, createdAt: now(), updatedAt: now(),
});
let fields: Field[] = [
  field('f1', 'Impact', 'select', true, [
    { id: 'o1', name: 'High', color: 'red' },
    { id: 'o2', name: 'Medium', color: 'orange' },
    { id: 'o3', name: 'Low', color: 'green' },
  ]),
  field('f2', 'Estimate (h)', 'number', true),
  field('f3', 'Area', 'multi_select', false, [
    { id: 'o4', name: 'Giao diện', color: 'blue' },
    { id: 'o5', name: 'Rust', color: 'orange' },
    { id: 'o6', name: 'Docs', color: 'pencil' },
  ]),
  field('f4', 'Reviewed', 'checkbox', true),
  field('f5', 'Spec', 'url', false),
  field('f6', 'Release', 'date', true),
  field('f7', 'Customer', 'text', false),
  { ...field('f8', 'Old estimate', 'number', false), deleted: true },
];
const FIELD_LIMIT = 50;
const findField = (key: string) => {
  const f = fields.find((x) => x.id === key || x.name.toLowerCase() === String(key).toLowerCase());
  if (!f) throw err('not_found', 'No field with that id or name.');
  return f;
};
const checkFieldName = (name: unknown, self?: Field): string => {
  const v = typeof name === 'string' ? name.trim() : '';
  if (!v) throw err('invalid', 'A field needs a name.');
  if (fields.some((f) => f !== self && !f.deleted && f.name.toLowerCase() === v.toLowerCase())) {
    throw err('invalid', `There is already a field named “${v}”. Pick another name.`);
  }
  return v;
};
/** The value as stored, or null (= empty, removed from the task). Rejects what doesn't fit the kind. */
function checkValue(f: Field, value: FieldValue): FieldValue {
  if (value === null || value === '' || (Array.isArray(value) && value.length === 0)) return null;
  const bad = () => err('invalid', `That is not a valid value for “${f.name}” (${f.kind.replace('_', '-')}).`);
  switch (f.kind) {
    case 'number':
      if (typeof value !== 'number' || !Number.isFinite(value)) throw bad();
      return value;
    case 'checkbox':
      if (typeof value !== 'boolean') throw bad();
      return value;
    case 'select':
      if (typeof value !== 'string' || !f.options.some((o) => o.id === value)) throw bad();
      return value;
    case 'multi_select':
      if (!Array.isArray(value) || value.some((v) => !f.options.some((o) => o.id === v))) throw bad();
      return f.options.filter((o) => value.includes(o.id)).map((o) => o.id);
    case 'date':
      if (typeof value !== 'string') throw bad();
      return parseDate(f.name, value);
    default:
      if (typeof value !== 'string') throw bad();
      return value.trim() || null;
  }
}
/** A row's values as the UI sees them: active fields only, options that still exist. */
const liveValues = (r: Row): Record<string, FieldValue> => {
  const out: Record<string, FieldValue> = {};
  for (const f of fields) {
    if (f.deleted) continue;
    let v = r.values[f.id];
    if (f.kind === 'select' && !f.options.some((o) => o.id === v)) v = null;
    if (f.kind === 'multi_select' && Array.isArray(v)) v = v.filter((id) => f.options.some((o) => o.id === id));
    if (v !== null && v !== undefined && !(Array.isArray(v) && v.length === 0)) out[f.id] = v;
  }
  return out;
};

// Task dates (docs/ipc.md): "YYYY-MM-DD", a real day; the start never after the due date. Same messages as the core.
const DATE_EXAMPLE = '2026-03-14';
const daysIn = (y: number, m: number) => [31, (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0 ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m - 1] ?? 0;
function parseDate(field: string, value: string | undefined): string | null {
  const v = (value ?? '').trim();
  if (!v) return null;
  if (!/^\d{4}-\d{2}-\d{2}$/.test(v)) {
    throw err('invalid', `${field} "${v}" is not a date in the format YYYY-MM-DD (e.g. ${DATE_EXAMPLE}): a calendar day, without a time.`);
  }
  const [y, m, d] = v.split('-').map(Number);
  if (y === 0 || m < 1 || m > 12 || d < 1 || d > daysIn(y, m)) {
    throw err('invalid', `${field} "${v}" is not a real day. Use the format YYYY-MM-DD (e.g. ${DATE_EXAMPLE}).`);
  }
  return v;
}
function checkOrder(start: string | null, due: string | null) {
  if (start && due && start > due) {
    throw err('invalid', `The start date (${start}) is after the due date (${due}). Pick a start date on or before the due date, or a later due date.`);
  }
}

// Task updates (timeline): plain text up to 10 000 characters, a moment in a sensible range.
interface UpdateRow extends TaskUpdate {
  deleted: boolean;
}
let taskUpdates: UpdateRow[] = [];
const UPDATE_TEXT_LIMIT = 10_000;
const AT_MIN = Date.UTC(1970, 0, 1);
const AT_MAX = Date.UTC(9999, 11, 31, 23, 59, 59, 999);
const checkUpdateText = (text: unknown): string => {
  const v = typeof text === 'string' ? text.trim() : '';
  if (!v) throw err('invalid', 'An update needs some text: write what happened.');
  if ([...v].length > UPDATE_TEXT_LIMIT) throw err('invalid', `An update can hold up to 10 000 characters (this one has ${[...v].length}). Shorten it or split it in two.`);
  return v;
};
const checkAt = (at: unknown): number => {
  if (typeof at !== 'number' || !Number.isFinite(at) || at < AT_MIN || at > AT_MAX) {
    throw err('invalid', 'That date and time is out of range. Pick a moment between the years 1970 and 9999.');
  }
  return Math.round(at);
};
const updateView = (u: UpdateRow): TaskUpdate => {
  const { deleted: _deleted, ...rest } = u;
  return rest;
};
const findUpdate = (key: string) => {
  const u = taskUpdates.find((x) => x.id === key);
  if (!u) throw err('not_found', 'No update with that id.');
  return u;
};
const addUpdate = (taskId: string, text: string, at: number, author = '', move?: { from: string; to: string }, authorPerson = ''): UpdateRow => {
  const u: UpdateRow = {
    id: id('upd'), taskId, at, text, author, authorPerson, createdAt: now(), updatedAt: now(), deleted: false,
    kind: move ? 'move' : '', fromColumn: move?.from ?? '', toColumn: move?.to ?? '',
  };
  taskUpdates.push(u);
  return u;
};
/** A column change is the app's record: not edited or deleted on its own (as core). */
const checkWritten = (u: UpdateRow) => {
  if (u.kind === 'move') {
    throw err('invalid', `That entry records a column change (from "${u.fromColumn}" to "${u.toColumn}"); the app keeps those as they are. Add an update to say more.`);
  }
};
/** Who acts (as core's `actor`, D122): the signed-in account, with its member's person on a project. */
const actor = (): [string, string] => {
  const user = account.user;
  if (!user) return ['', ''];
  return [user.name || user.email, projectOf(currentBoard) ? `person-${user.id}` : ''];
};
/** A column change on a task's timeline (as core's `record_move`), by whoever moved it. */
const recordMove = (taskId: string, from: string, to: string, at = now(), by: [string, string] = actor()) =>
  addUpdate(taskId, `Moved from “${from}” to “${to}”.`, at, by[0], { from, to }, by[1]);
addUpdate(rows[0].id, 'Tái hiện được lỗi trên Windows với bộ gõ Unikey (NFD).', now() - 26 * 60 * MIN, 'Đặng Thuỳ Trâm');
addUpdate(rows[0].id, 'Đã gửi bản sửa thử cho An kiểm tra.\nCòn thiếu test cho chuỗi có dấu kép.', now() - 3 * 60 * MIN, 'Đặng Thuỳ Trâm');
addUpdate(rows[0].id, 'Called the customer: the bug only shows in the search box, not in titles.', now() - 2 * DAY);
recordMove(rows[0].id, 'Inprocess', 'Waiting confirm', now() - 3 * DAY, ['Đặng Thuỳ Trâm', '']);
recordMove(rows[0].id, 'Waiting confirm', 'Pending', now() - 30 * 60 * MIN, ['Claude', '']);
// Entries written by AI apps through MCP (signed with the app's name, no person; D111, D129).
addUpdate(rows[0].id, 'Found the cause: the search box compares NFD input with NFC titles. Normalising both to NFC fixes it.', now() - 25 * MIN, 'Claude');
addUpdate(rows[0].id, 'Checked the Windows build: Unikey and Telex both work after the fix.', now() - 20 * MIN, 'Gemini CLI');
addUpdate(rows[0].id, 'Added a test for titles with stacked diacritics.', now() - 15 * MIN, 'Codex');
Object.assign(rows[1], { createdBy: 'Claude', createdByPerson: '' });

const settings = new Map<string, string>();
/** When each trashed task went to the trash (`TrashedTask.trashedAt`), by task id, on every board. */
const trashedAt = new Map<string, number>();
const toTrash = (r: Row, ago = 0) => {
  rows.splice(rows.indexOf(r), 1);
  r.deleted = true;
  trash.unshift(r);
  trashedAt.set(r.id, now() - ago);
};
add('Thử bảng màu cũ cho chế độ tối', 'c2', 't2', 'DESIGN.md', ['p1'], {
  ago: 3 * DAY,
  description: 'Bảng màu thử nghiệm, **đã thay** bằng bảng màu đêm mới.\n\n- [x] Đo độ tương phản\n- [ ] Chụp màn hình',
});
toTrash(rows[rows.length - 1], 2 * 60 * MIN);
add('Old onboarding checklist', 'c1', 't4', '', [], { ago: 9 * DAY, description: 'Replaced by the MCP setup guide in Settings → MCP.' });
toTrash(rows[rows.length - 1], 4 * DAY);

// Notes: Vietnamese and English, headings, task lists, code, links; one pinned, one in the trash.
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

/** A task's code (D119): the board's code and its number, `WEB-00011`, or `#00011` on a board without a code. */
const codeOf = (r: Row) => {
  if (r.number === null) return '';
  const n = String(r.number).padStart(5, '0');
  const code = projectOf(currentBoard)?.code;
  return code ? `${code}-${n}` : `#${n}`;
};

// Drawings, as core (docs/ipc.md → Drawings): titles cleaned to one line, pinned first, `elementCount` = live
// elements; `drawings_apply` writes whole elements, all or nothing, and erasing an element also erases the connectors
// bound to it. Element ids are global: an element belongs to one drawing. One sample: two boxes joined by an arrow.
type DrawingRow = Omit<Drawing, 'elementCount'>;
interface ElementRow extends DrawingElement {
  drawingId: string;
}
const UNTITLED_DRAWING = 'Untitled drawing';
const DRAWING_TITLE_LIMIT = 500;
const ELEMENT_TEXT_LIMIT = 10_000;
const DRAWING_ELEMENT_LIMIT = 10_000;
const ERASED_KEPT = 7 * DAY;
const ELEMENT_KINDS = ['stroke', 'shape', 'connector', 'text'];
const STROKE_TOOLS = ['pen', 'highlighter'];
const INKS = ['ink', 'pencil', 'blue', 'green', 'red', 'orange'];
const FILLS = ['pencil', 'blue', 'yellow', 'green', 'pink', 'orange', 'red'];
let drawings: DrawingRow[] = [];
let drawingElements: ElementRow[] = [];

function seedDrawing() {
  const t = now() - 3 * 60 * MIN;
  const d: DrawingRow = { id: id('drawing'), title: 'Luồng đồng bộ', pinned: false, createdAt: t - 2 * DAY, updatedAt: t, deleted: false };
  const element = (kind: DrawingElement['kind'], sortKey: string, x: Partial<ElementRow>): ElementRow => ({
    id: id('el'), drawingId: d.id, kind, shape: '', sortKey, groupId: '', geometry: {}, style: {}, text: '', binding: {},
    createdAt: t, updatedAt: t, deleted: false, ...x,
  });
  const box = (text: string, left: number, fill: string, sortKey: string) =>
    element('shape', sortKey, { shape: 'rect', geometry: { x: left, y: 120, w: 200, h: 90, angle: 0 }, style: { stroke: 'ink', fill }, text });
  const app = box('Ứng dụng\n(SQLite)', 80, 'blue', 'V');
  const server = box('Máy chủ đồng bộ\n(PostgreSQL)', 440, 'green', 'W');
  const arrow = element('connector', 'X', {
    geometry: { points: [[280, 165], [440, 165]] },
    style: { stroke: 'ink' },
    text: 'đẩy / kéo',
    binding: { from: { element: app.id, side: 'e' }, to: { element: server.id, side: 'w' }, route: 'straight' },
  });
  drawings.push(d);
  drawingElements.push(app, server, arrow);
}
seedDrawing();

const bySortKey = (x: { sortKey: string; id: string }, y: { sortKey: string; id: string }) =>
  x.sortKey < y.sortKey ? -1 : x.sortKey > y.sortKey ? 1 : x.id < y.id ? -1 : x.id > y.id ? 1 : 0;
/** A drawing's live elements, bottom first. */
const liveElements = (drawingId: string): DrawingElement[] =>
  drawingElements
    .filter((e) => e.drawingId === drawingId && !e.deleted)
    .sort(bySortKey)
    .map(({ drawingId: _drawingId, ...e }) => e);
/** What search reads besides the title: the text of the live elements, a line each. */
const drawingText = (drawingId: string) =>
  liveElements(drawingId)
    .map((e) => e.text)
    .filter(Boolean)
    .join('\n');
const drawingView = (d: DrawingRow): Drawing => ({
  ...d,
  elementCount: drawingElements.filter((e) => e.drawingId === d.id && !e.deleted).length,
});
/** Live drawings: pinned first, then most recently changed. */
const liveDrawings = () =>
  drawings.filter((d) => !d.deleted).sort((x, y) => Number(y.pinned) - Number(x.pinned) || y.updatedAt - x.updatedAt || (x.id < y.id ? -1 : 1));
/** By id (the trash included) or exact title (case-insensitive, live drawings only). */
const findDrawing = (key: string): DrawingRow => {
  const k = String(key ?? '').trim();
  const byId = drawings.find((d) => d.id === k);
  if (byId) return byId;
  const live = liveDrawings();
  const matches = live.filter((d) => d.title.toLowerCase() === k.toLowerCase());
  if (matches.length === 1) return matches[0];
  if (matches.length > 1) {
    throw err('ambiguous', `"${k}" matches ${matches.length} drawings: ${matches.map((d) => `"${d.title}" (${d.id})`).join('; ')}. Use the id instead.`);
  }
  const titles = live.slice(0, 20).map((d) => d.title);
  throw err('not_found', `Drawing "${k}" not found.${titles.length ? ` Valid drawings: ${titles.join(', ')}.` : ''}`);
};
/** One line: control characters to spaces, runs of spaces collapsed, trimmed ("" when nothing is left). */
const cleanDrawingTitle = (title: string | undefined): string => {
  const v = (title ?? '').normalize('NFC').replace(/\p{Cc}/gu, ' ').split(/\s+/).filter(Boolean).join(' ');
  if ([...v].length > DRAWING_TITLE_LIMIT) {
    throw err('invalid', `Drawing titles can be at most ${DRAWING_TITLE_LIMIT} characters; write the rest on the drawing itself.`);
  }
  return v;
};
const dropDrawings = (ids: string[]) => {
  drawings = drawings.filter((d) => !ids.includes(d.id));
  drawingElements = drawingElements.filter((e) => !ids.includes(e.drawingId));
};

const isRecord = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const isCoordinate = (v: unknown) => typeof v === 'number' && Number.isFinite(v) && Math.abs(v) <= 10_000_000;
const checkElementId = (v: unknown, what: string): string => {
  if (typeof v !== 'string' || !/^[A-Za-z0-9_-]{1,64}$/.test(v)) {
    throw err('invalid', `"${v}" is not a valid ${what} id: use 1 to 64 letters, digits, '-' or '_' (a UUID).`);
  }
  return v;
};
const checkPoints = (points: unknown, min: number, what: string) => {
  if (!Array.isArray(points) || points.length < min) throw err('invalid', `${what} needs at least ${min} point(s): "points": [[x, y], …].`);
  if (points.some((p) => !Array.isArray(p) || p.length < 2 || p.length > 3 || !p.every(isCoordinate))) {
    throw err('invalid', `Each point of ${what} is [x, y] or [x, y, pressure].`);
  }
};
const checkEnd = (end: unknown, which: string): string | null => {
  if (!isRecord(end)) throw err('invalid', `A connector's binding needs "${which}": {"element": id} or {"point": [x, y]}.`);
  if (end.element !== undefined) {
    if (end.side !== undefined && !['n', 'e', 's', 'w', 'auto'].includes(end.side as string)) {
      throw err('invalid', `"${which}.side" is one of n, e, s, w, auto.`);
    }
    return checkElementId(end.element, 'element');
  }
  if (!Array.isArray(end.point) || end.point.length !== 2 || !end.point.every(isCoordinate)) {
    throw err('invalid', `A connector's "${which}" is {"element": id} or {"point": [x, y]}.`);
  }
  return null;
};
/** An element's text as stored: line endings `\n`, other control characters except tab dropped. */
const cleanElementText = (text: string) =>
  [...text.replace(/\r\n?/g, '\n')].filter((c) => c === '\n' || c === '\t' || (c >= ' ' && c !== '\u007f')).join('');
/** The element as stored (defaults filled in) and the elements its binding names; rejects what core rejects. */
function checkElement(input: ElementInput): { el: ElementInput; bound: string[] } {
  const el: ElementInput = {
    id: checkElementId(input.id, 'element'),
    kind: input.kind,
    shape: (input.shape ?? '').trim(),
    sortKey: input.sortKey,
    groupId: input.groupId ?? '',
    geometry: input.geometry ?? {},
    style: input.style ?? {},
    text: cleanElementText(input.text ?? ''),
    binding: input.binding ?? {},
    deleted: !!input.deleted,
  };
  if (!ELEMENT_KINDS.includes(el.kind)) throw err('invalid', `"${el.kind}" is not an element kind. Use one of: ${ELEMENT_KINDS.join(', ')}.`);
  // Which outlines exist is core's list (`drawings::SHAPES`); the preview only asks for one. Spelling the list here
  // would trip the design lint, which reads one of the names as a Tailwind radius class.
  if (el.kind === 'shape' && !el.shape) throw err('invalid', 'A shape needs its outline ("rect", "ellipse", …).');
  if (el.kind === 'stroke' && !STROKE_TOOLS.includes(el.shape)) {
    throw err('invalid', `A stroke is drawn with one of: ${STROKE_TOOLS.join(', ')} (not "${el.shape}").`);
  }
  if ((el.kind === 'connector' || el.kind === 'text') && el.shape) throw err('invalid', `A ${el.kind} has no shape; send "".`);
  if (typeof el.sortKey !== 'string' || !/^[0-9A-Za-z]+$/.test(el.sortKey) || el.sortKey.endsWith('0')) {
    throw err('invalid', `"${el.sortKey}" is not a valid sort key (base-62, no trailing 0).`);
  }
  if (el.groupId) checkElementId(el.groupId, 'group');
  const g = el.geometry;
  if (!isRecord(g)) throw err('invalid', "An element's geometry must be a JSON object.");
  if (el.kind === 'shape' || el.kind === 'text') {
    if (!['x', 'y', 'w', 'h'].every((k) => isCoordinate(g[k]))) throw err('invalid', `A ${el.kind} needs "x", "y", "w" and "h" in its geometry.`);
    if ((g.w as number) < 0 || (g.h as number) < 0) throw err('invalid', "A width or height can't be negative.");
  } else {
    checkPoints(g.points, el.kind === 'connector' ? 2 : 1, `A ${el.kind}`);
  }
  if (JSON.stringify(g).length > 128 * 1024) {
    throw err('invalid', `This ${el.kind} is too big to save (its shape takes over 128 KB). Draw it as several strokes.`);
  }
  const s = el.style;
  if (!isRecord(s)) throw err('invalid', "An element's style must be a JSON object.");
  if (s.stroke != null && !INKS.includes(s.stroke as string)) throw err('invalid', `"${s.stroke}" is not a stroke colour of a drawing. Use one of: ${INKS.join(', ')}.`);
  if (s.fill != null && s.fill !== 'none' && !FILLS.includes(s.fill as string)) {
    throw err('invalid', `"${s.fill}" is not a fill colour of a drawing. Use one of: ${FILLS.join(', ')}, none.`);
  }
  const b = el.binding;
  if (!isRecord(b)) throw err('invalid', "An element's binding must be a JSON object.");
  const bound: string[] = [];
  if (el.kind !== 'connector') {
    if (Object.keys(b).length) throw err('invalid', `Only connectors have a binding; a ${el.kind} has {}.`);
  } else {
    for (const which of ['from', 'to']) {
      const target = checkEnd(b[which], which);
      if (target) bound.push(target);
    }
    if (b.route !== undefined && b.route !== 'straight' && b.route !== 'elbow') throw err('invalid', 'A connector\'s "route" is "straight" or "elbow".');
    if (bound.includes(el.id)) throw err('invalid', "A connector can't be bound to itself.");
  }
  if ([...el.text].length > ELEMENT_TEXT_LIMIT) throw err('invalid', `An element's text can be at most ${ELEMENT_TEXT_LIMIT} characters.`);
  return { el, bound };
}

/** `drawings_apply`: one change, all or nothing; a drawing in the trash can't be changed. */
function applyElements(key: string, changes: ElementChanges): AppliedChanges {
  const checked = (changes.upserts ?? []).map(checkElement);
  const inChange = new Set<string>();
  for (const { el } of checked) {
    if (inChange.has(el.id)) throw err('invalid', `Element ${el.id} appears twice in one change.`);
    inChange.add(el.id);
  }
  const d = findDrawing(key);
  if (d.deleted) throw err('invalid', `"${d.title}" is in the trash. Restore it before drawing on it.`);
  // Work on a copy, kept only when the whole change is valid.
  const staged = new Map(drawingElements.map((e) => [e.id, e]));
  const t = now();
  const stored = (e: ElementInput) => JSON.stringify([e.shape, e.sortKey, e.groupId, e.geometry, e.style, e.text, e.binding, e.deleted]);
  for (const { el, bound } of checked) {
    const old = staged.get(el.id);
    if (old && old.drawingId !== d.id) throw err('invalid', `Element ${el.id} belongs to another drawing; give a new element a new id.`);
    if (old && old.kind !== el.kind) {
      throw err('invalid', `Element ${el.id} is a ${old.kind}; an element's kind never changes (erase it and draw a new one).`);
    }
    for (const target of bound) {
      if (!inChange.has(target) && staged.get(target)?.drawingId !== d.id) {
        throw err('invalid', `Connector ${el.id} is bound to ${target}, which is not an element of this drawing.`);
      }
    }
    // An element written as it already is keeps its updatedAt.
    if (!old || stored(old) !== stored(el)) staged.set(el.id, { ...el, drawingId: d.id, createdAt: old?.createdAt ?? t, updatedAt: t });
  }
  const erased: string[] = [];
  for (const eid of changes.erase ?? []) {
    checkElementId(eid, 'element');
    if (staged.get(eid)?.drawingId !== d.id) throw err('not_found', `Element "${eid}" not found. Valid elements: an id from drawings_get.`);
    if (!erased.includes(eid)) erased.push(eid);
  }
  if (erased.length) {
    // The live connectors bound to an element asked for go too (once: not the connectors bound to those).
    const targets = new Set(erased);
    for (const e of staged.values()) {
      if (e.drawingId !== d.id || e.kind !== 'connector' || e.deleted || targets.has(e.id)) continue;
      const ends = [e.binding.from, e.binding.to].map((end) => (isRecord(end) ? end.element : undefined));
      if (ends.some((x) => typeof x === 'string' && targets.has(x))) erased.push(e.id);
    }
    for (const eid of erased) {
      const e = staged.get(eid)!;
      if (!e.deleted) staged.set(eid, { ...e, deleted: true, updatedAt: t });
    }
  }
  const live = [...staged.values()].filter((e) => e.drawingId === d.id && !e.deleted).length;
  if (live > DRAWING_ELEMENT_LIMIT) {
    throw err('invalid', `A drawing can hold at most ${DRAWING_ELEMENT_LIMIT} elements. Start a new drawing for the rest.`);
  }
  drawingElements = [...staged.values()];
  if (checked.length || erased.length) d.updatedAt = t;
  return { drawing: drawingView(d), erased };
}

/** `search` hits of kind 'drawing', with their rank (0: every word in the title), as core. */
function searchDrawings(text: string): { rank: number; hit: SearchHit }[] {
  const terms = fold(text).split(/\s+/).filter(Boolean);
  if (!terms.length) return [];
  return liveDrawings().flatMap((d) => {
    const body = drawingText(d.id);
    const [title, folded] = [fold(d.title), fold(body)];
    if (!terms.every((w) => title.includes(w) || folded.includes(w))) return [];
    const at = terms.map((w) => folded.indexOf(w)).find((i) => i >= 0);
    let snippet: string | null = null;
    if (at !== undefined) {
      // ~100 characters around the first word found in the text (from the start when folding changed the length).
      const start = Math.max(0, (body.length === folded.length ? at : 0) - 40);
      const end = Math.min(body.length, start + 100);
      snippet = `${start > 0 ? '…' : ''}${body.slice(start, end).split(/\s+/).filter(Boolean).join(' ')}${end < body.length ? '…' : ''}`;
    }
    const hit: SearchHit = { kind: 'drawing', id: d.id, title: d.title, container: null, snippet };
    return [{ rank: terms.every((w) => title.includes(w)) ? 0 : 1, hit }];
  });
}

function handleDrawings(cmd: string, a: Args): unknown {
  switch (cmd) {
    case 'drawings_list': {
      const f = (a.filter ?? {}) as DrawingFilter;
      const words = fold(f.text ?? '').split(/\s+/).filter(Boolean);
      const hits = liveDrawings().filter((d) => words.every((w) => fold(`${d.title}\n${drawingText(d.id)}`).includes(w)));
      return (f.limit !== undefined ? hits.slice(0, f.limit) : hits).map(drawingView);
    }
    case 'drawings_get': {
      const d = findDrawing(a.drawing);
      return { drawing: drawingView(d), elements: liveElements(d.id) };
    }
    case 'drawings_open': {
      const d = findDrawing(a.drawing);
      const before = now() - ERASED_KEPT;
      drawingElements = drawingElements.filter((e) => !(e.drawingId === d.id && e.deleted && e.updatedAt < before));
      return { drawing: drawingView(d), elements: liveElements(d.id) };
    }
    case 'drawings_create': {
      const input = (a.input ?? {}) as NewDrawing;
      const t = now();
      const d: DrawingRow = {
        id: id('drawing'), title: cleanDrawingTitle(input.title) || UNTITLED_DRAWING, pinned: !!input.pinned, createdAt: t, updatedAt: t, deleted: false,
      };
      drawings.push(d);
      return drawingView(d);
    }
    case 'drawings_update': {
      const d = findDrawing(a.drawing);
      const p = (a.patch ?? {}) as DrawingPatch;
      const title = p.title !== undefined ? cleanDrawingTitle(p.title) : d.title;
      if (!title) throw err('invalid', 'A drawing needs a title.');
      // Pinning alone does not move updatedAt.
      if (title !== d.title) Object.assign(d, { title, updatedAt: now() });
      if (p.pinned !== undefined) d.pinned = p.pinned;
      return drawingView(d);
    }
    case 'drawings_delete':
    case 'drawings_restore': {
      const d = findDrawing(a.drawing);
      const trashed = cmd === 'drawings_delete';
      if (d.deleted !== trashed) Object.assign(d, { deleted: trashed, updatedAt: now() });
      return drawingView(d);
    }
    case 'drawings_purge': {
      const d = findDrawing(a.drawing);
      if (!d.deleted) throw err('invalid', `"${d.title}" is not in the trash. Delete it first; only drawings in the trash can be deleted for good.`);
      dropDrawings([d.id]);
      return null;
    }
    case 'drawings_list_trash':
      return drawings
        .filter((d) => d.deleted)
        .sort((x, y) => y.updatedAt - x.updatedAt || (x.id < y.id ? -1 : 1))
        .map(drawingView);
    case 'drawings_empty_trash': {
      const ids = drawings.filter((d) => d.deleted).map((d) => d.id);
      dropDrawings(ids);
      return ids.length;
    }
    case 'drawings_apply':
      return applyElements(a.drawing, (a.changes ?? {}) as ElementChanges);
    case 'drawings_export':
    case 'files_save':
    case 'files_save_to_folder':
      throw err('invalid', 'Files need the desktop app.');
    default:
      throw err('invalid', `Mock backend: unknown command ${cmd}`);
  }
}

const view = (r: Row): Task => {
  const t = types.find((x) => x.id === r.typeId);
  const { assigneeIds, ...rest } = r;
  return {
    ...rest,
    code: codeOf(r),
    projectId: currentBoard,
    columnName: columns.find((c) => c.id === r.columnId)?.name ?? '',
    typeName: t?.name ?? null,
    typeColor: t?.color ?? null,
    // Assignees carry no picture (the people list does, D121).
    assignees: assigneeIds
      .map((pid) => people.find((p) => p.id === pid))
      .filter((p): p is Person => !!p)
      .map(({ id: pid, name }) => ({ id: pid, name })),
    values: liveValues(r),
  };
};
const colView = (c: Omit<Column, 'taskCount'>): Column => ({ ...c, taskCount: rows.filter((r) => r.columnId === c.id).length });
const err = (code: string, message: string) => ({ code, message });
const findCol = (key: string) => columns.find((c) => c.id === key || c.name.toLowerCase() === key.toLowerCase());
const findType = (key: string) => types.find((t) => t.id === key || t.name.toLowerCase() === key.toLowerCase());
/**
 * People by name or id; on the personal board unknown names create people. On a project only its members can be named,
 * plus `keep` (a task's current assignees), and nobody is created (as core, D123).
 */
const personIds = (names: string[], keep: string[] = []) =>
  names.map((n) => {
    let p = people.find((x) => x.id === n || x.name.toLowerCase() === n.toLowerCase());
    const project = projectOf(currentBoard);
    if (project) {
      const members = project.members.map((m) => m.personId);
      const allowed = (x: Person) => members.includes(x.id) || keep.includes(x.id);
      p = people.find((x) => allowed(x) && (x.id === n || x.name.toLowerCase() === n.toLowerCase()));
      if (!p) {
        const names = people.filter((x) => members.includes(x.id)).map((x) => x.name);
        throw err(
          'invalid',
          `Tasks on “${project.name}” go to its members, and “${n}” isn't one. ${names.length ? `Its members: ${names.join(', ')}.` : 'It has no other members yet.'} To add someone, invite them in the project's Settings… first.`,
        );
      }
      return p.id;
    }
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
  // The local profile has the personal board only.
  if (!user) showBoard(PERSONAL);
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
        const user = meUser();
        const timer = setTimeout(() => {
          signInWait = null;
          const liveDrawingCount = liveDrawings().length;
          if (!account.known && (rows.length > 0 || notes.length > 0 || liveDrawingCount > 0)) {
            resolve({
              kind: 'askImport',
              user,
              localSummary: {
                tasks: rows.length, notes: notes.length, drawings: liveDrawingCount, columns: columns.length, types: types.length, people: people.length,
              },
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
      switchProfile(meUser());
      return accountStatus();
    case 'account_sign_out':
      switchProfile(null);
      return accountStatus();
    case 'account_set_avatar':
    case 'account_remove_avatar': {
      if (!account.user) throw err('invalid', 'Sign in to change your picture.');
      if (cmd === 'account_set_avatar') {
        if (!/^data:image\/(png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/.test(String(a.avatar))) throw err('invalid', 'That picture is not a PNG, JPEG or WebP image.');
        if (String(a.avatar).length > 32 * 1024) throw err('invalid', 'That picture is too large (32 KB at most). Pick a smaller one.');
        myAvatar.custom = String(a.avatar);
      } else {
        myAvatar.custom = '';
      }
      account.user = meUser();
      // Members see it on the projects' boards after the next sync.
      afterSync(() => {
        syncMemberPeople();
        void emit(DATA_CHANGED_EVENT);
      }, 700);
      return accountStatus();
    }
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

// Projects (shared boards). Each board has its own columns, tasks, types, people, fields and updates; the `let`
// bindings above point at the current one (`showBoard`). Membership commands answer at once and the change "arrives
// with the next sync": applied a moment later and announced with workdesk://projects-changed, like the app.
interface BoardData {
  columns: typeof columns;
  rows: Row[];
  trash: Row[];
  types: TaskType[];
  people: Person[];
  fields: Field[];
  taskUpdates: UpdateRow[];
}
const PERSONAL = 'w-me';
const ME: AccountUser = { id: 'u1', email: 'tram@example.com', name: 'Đặng Thuỳ Trâm', avatar: AVATARS.u1, avatarCustom: false };
/** The signed-in account's own picture: one it uploaded, else its Google picture (D121). */
const myAvatar = { custom: '', google: AVATARS.u1 };
/** The signed-in account as the app sees it. */
const meUser = (): AccountUser => ({ ...ME, avatar: avatarOfUser(ME.id), avatarCustom: !!myAvatar.custom });
const avatarOfUser = (userId: string) => (userId === ME.id ? myAvatar.custom || myAvatar.google : (AVATARS[userId] ?? ''));
/** The project `boardId` is, if it is one. */
const projectOf = (boardId: string) => projects.find((p) => p.id === boardId);
/** Every project's members have their person on its board, with their account's picture (as the server, D121/D123). */
function syncMemberPeople() {
  for (const p of projects) {
    const b = boards.get(p.id);
    if (!b) continue;
    for (const m of p.members) {
      const person = b.people.find((x) => x.id === m.personId);
      if (person) person.avatar = avatarOfUser(m.userId);
      else b.people.push({ id: m.personId, name: m.name, avatar: avatarOfUser(m.userId) });
    }
  }
}
const HA = { userId: 'u9', name: 'Phạm Thu Hà', email: 'ha@example.com' };
const AN = { userId: 'u2', name: 'Nguyễn Văn An', email: 'an@example.com' };
const boards = new Map<string, BoardData>([[PERSONAL, { columns, rows, trash, types, people, fields, taskUpdates }]]);
let currentBoard = PERSONAL;

function showBoard(boardId: string) {
  const b = boards.get(boardId) ?? boards.get(PERSONAL)!;
  currentBoard = boards.has(boardId) ? boardId : PERSONAL;
  ({ columns, rows, trash, types, people, fields, taskUpdates } = b);
}

/** A new board with the default columns and types; `seed` adds tasks to it (it is current while seeding). */
function newBoard(boardId: string, seed?: () => void): BoardData {
  const b: BoardData = {
    columns: [
      ['Pending', 'pencil'],
      ['Inprocess', 'blue'],
      ['Waiting confirm', 'yellow'],
      ['Done', 'green'],
      ['Blocking', 'red'],
    ].map(([name, color], i) => ({
      id: id('c'), name, color: color as Color, sortKey: String(i), done: name === 'Done', createdAt: now(), updatedAt: now(),
    })),
    rows: [],
    trash: [],
    types: [
      { id: id('t'), name: 'Bug', color: 'pink', sortKey: '0' },
      { id: id('t'), name: 'Feature', color: 'blue', sortKey: '1' },
    ],
    people: [],
    fields: [],
    taskUpdates: [],
  };
  boards.set(boardId, b);
  syncMemberPeople();
  if (seed) {
    const back = currentBoard;
    showBoard(boardId);
    seedingProject = !!projectOf(boardId);
    seed();
    seedingProject = false;
    showBoard(back);
  }
  return b;
}

const member = (m: { userId: string; name: string; email: string }, role: ProjectMember['role'], joinedAt: number): ProjectMember => ({
  ...m,
  role,
  joinedAt,
  personId: `person-${m.userId}`,
});
type MockProject = Omit<Project, 'current'>;
/** The emoji `cp` (by code point: the design check keeps emoji out of the source) as a project icon. */
const emojiIcon = (cp: number) => `emoji:${String.fromCodePoint(cp)}`;
const projects: MockProject[] = [
  {
    id: 'w-web', name: 'Website relaunch', code: 'WEB', icon: emojiIcon(0x1f680), personal: false, role: 'owner', personId: `person-${ME.id}`, ownerId: ME.id, registered: true,
    members: [member({ userId: ME.id, name: ME.name, email: ME.email }, 'owner', now() - 30 * DAY), member(AN, 'manager', now() - 20 * DAY)],
    invites: [{ email: 'lan@example.com', invitedAt: now() - 2 * DAY, role: 'developer' }],
  },
  {
    id: 'w-design', name: 'Nhóm thiết kế', code: 'DSN', icon: '', personal: false, role: 'manager', personId: `person-${ME.id}`, ownerId: HA.userId, registered: true,
    members: [member(HA, 'owner', now() - 60 * DAY), member({ userId: ME.id, name: ME.name, email: ME.email }, 'manager', now() - 10 * DAY), member(AN, 'manager', now() - 5 * DAY)],
    invites: [],
  },
];
newBoard('w-web', () => {
  const [an] = personIds(['Nguyễn Văn An']);
  add('Thiết kế lại trang chủ', columns[1].id, types[1].id, 'Figma', [an], { dueDate: dayFromToday(4), priority: 'high', ago: 30 * MIN });
  add('Viết nội dung trang Giới thiệu', columns[0].id, null, '', [], { ago: DAY });
  add('Đo tốc độ tải trang', columns[3].id, types[0].id, 'https://pagespeed.web.dev/', [an], { ago: 3 * DAY });
  add('Gửi bản phác thảo cho khách hàng', columns[2].id, null, 'Email', [an], { dueDate: dayFromToday(0), ago: 2 * 60 * MIN });
  add('Banner khuyến mãi cũ', columns[0].id, types[1].id, '', [an], { ago: 5 * DAY, description: 'Không dùng nữa: chiến dịch đã kết thúc.' });
  toTrash(rows[rows.length - 1], DAY);
});
newBoard('w-design', () => {
  const [ha] = personIds(['Phạm Thu Hà']);
  add('Bộ icon vẽ tay cho bản 0.3', columns[1].id, types[1].id, '', [ha], { ago: 2 * 60 * MIN });
  add('Chọn bảng màu cho chế độ tối', columns[0].id, null, 'DESIGN.md', [], { ago: 2 * DAY });
});
let invitations: Invitation[] = [
  { projectId: 'w-q1', projectName: 'Kế hoạch Q1', invitedByName: HA.name, invitedByEmail: HA.email, invitedAt: now() - 3 * 60 * MIN, role: 'developer' },
];
/** The bell's General tab, as the sync would have pulled it: An assigned you a task, Hà made you a manager. */
const general: Omit<GeneralNotification, 'taskAvailable'>[] = [
  {
    id: '2', kind: 'taskAssigned', projectId: 'w-web', projectName: 'Website relaunch', taskId: boards.get('w-web')!.rows[0].id,
    taskTitle: 'Thiết kế lại trang chủ', role: '', actorName: AN.name, createdAt: now() - 25 * MIN, read: false,
  },
  {
    id: '1', kind: 'roleChanged', projectId: 'w-design', projectName: 'Nhóm thiết kế', taskId: '', taskTitle: '', role: 'manager',
    actorName: HA.name, createdAt: now() - 3 * 60 * MIN, read: false,
  },
];
/** `notifications_general`: the current project name and task title while they are here; [] in the local profile. */
const generalList = (): GeneralNotification[] =>
  account.user
    ? general.map((n) => {
        const task = n.taskId ? boards.get(n.projectId)?.rows.find((r) => r.id === n.taskId) : undefined;
        const p = projects.find((x) => x.id === n.projectId);
        return { ...n, projectName: p?.name ?? n.projectName, taskTitle: task?.title ?? n.taskTitle, taskAvailable: !!task };
      })
    : [];
/** Settings of this computer (`background_get` / `background_set`): a fresh install's defaults. */
const background: BackgroundSettings = {
  runInBackground: true, autostart: false, autostartAvailable: true, notifyGeneral: true, notifyInvitations: true, notifyDue: true,
};

const personalProject = (): Project => ({
  id: PERSONAL, name: 'Personal', code: '', icon: '', personal: true, role: 'owner', personId: '', ownerId: account.user ? ME.id : '',
  members: [], invites: [], registered: !!account.user, current: currentBoard === PERSONAL,
});
const listProjects = (): Project[] => [
  personalProject(),
  ...(account.user ? projects.map((p) => ({ ...p, current: p.id === currentBoard })) : []),
];
const projectsState = (): ProjectsState => ({ projects: listProjects(), invitations: account.user ? invitations : [] });
const needsAccount = () => {
  if (!account.user) throw err('needs_account', 'Projects need a Workdesk account. Sign in (Settings → Account) to create, share or join one.');
};
/** `?mock=offline`: every server call fails like it does without a network. */
const online = () => {
  if (scenario === 'offline') throw err('offline', "Can't reach the Workdesk server. Check your connection and try again.");
};
const findProject = (key: string): MockProject => {
  const k = String(key).toLowerCase();
  const p =
    projects.find((x) => x.id === key) ??
    projects.find((x) => x.code && x.code.toLowerCase() === k) ??
    projects.find((x) => x.name.toLowerCase() === k);
  if (!p) throw err('not_found', `No project “${key}”. Your projects: ${projects.map((x) => x.name).join(', ') || 'none'}.`);
  return p;
};
const checkProjectCode = (code: unknown, self?: MockProject): string => {
  const v = typeof code === 'string' ? code.trim().toUpperCase() : '';
  if (!v) throw err('invalid', 'A project needs a code: 2 to 10 letters or digits, e.g. WEB or APP2.');
  if (!/^[A-Z][A-Z0-9]{1,9}$/.test(v)) {
    throw err('invalid', `“${v}” can't be a project code: use 2 to 10 letters A–Z or digits, starting with a letter, e.g. WEB or APP2.`);
  }
  const other = projects.find((p) => p !== self && p.code === v);
  if (other) throw err('invalid', `“${other.name}” already has the code ${v}. Pick another code.`);
  return v;
};
const checkProjectIcon = (icon: unknown): string => {
  const v = typeof icon === 'string' ? icon.trim() : '';
  if (!v) return '';
  if (v.startsWith('emoji:') && v.length > 6 && [...v.slice(6)].length <= 16) return v;
  if (/^data:image\/(png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/.test(v)) {
    if (v.length > 96 * 1024) throw err('invalid', 'That image is too big for an icon (at most 96 KB once shrunk). Pick a simpler image.');
    return v;
  }
  throw err('invalid', 'An icon is an emoji or a PNG, JPEG or WebP image.');
};
const ownerOnly = (p: MockProject) => {
  if (p.role !== 'owner') {
    const owner = p.members.find((m) => m.role === 'owner')?.name ?? 'its owner';
    throw err('not_owner', `Only ${owner}, the owner of “${p.name}”, can do that.`);
  }
};
const checkProjectName = (name: unknown, self?: MockProject): string => {
  const v = typeof name === 'string' ? name.trim().replace(/\s+/g, ' ') : '';
  if (!v) throw err('invalid', 'A project needs a name.');
  if ([...v].length > 100) throw err('invalid', `A project name can have up to 100 characters (this one has ${[...v].length}).`);
  if (v.toLowerCase() === 'personal' || projects.some((p) => p !== self && p.name.toLowerCase() === v.toLowerCase())) {
    throw err('invalid', `There is already a board named “${v}”. Pick another name.`);
  }
  return v;
};
/** The server's answer arrives with the next sync: apply it in a moment and announce it. */
function afterSync(apply: () => void, ms = 900) {
  setTimeout(() => {
    const before = currentBoard;
    apply();
    if (!projects.some((p) => p.id === currentBoard)) showBoard(PERSONAL);
    void emit(PROJECTS_CHANGED_EVENT, structuredClone(projectsState()));
    if (before !== currentBoard) void emit(DATA_CHANGED_EVENT);
  }, ms);
}
const dropProject = (projectId: string) => {
  const i = projects.findIndex((p) => p.id === projectId);
  if (i >= 0) projects.splice(i, 1);
  boards.delete(projectId);
};
/**
 * Dev console: `__workdeskMock.removeMe('w-design')` plays "the owner removed you" for the browser preview;
 * `__workdeskMock.notificationOpen({ tab: 'due' })` plays a click on a system notification.
 */
(globalThis as Record<string, unknown>).__workdeskMock = {
  removeMe: (projectId: string) => afterSync(() => dropProject(projectId), 0),
  notificationOpen: (open: NotificationOpen) => void emit(NOTIFICATION_OPEN_EVENT, open),
};

function moveTaskToProject(taskKey: string, projectKey: string, fromKey?: string): Task {
  if (fromKey) return onBoard(fromKey, () => moveTaskToProject(taskKey, projectKey));
  needsAccount();
  const targetId = projectKey === PERSONAL || String(projectKey).toLowerCase() === 'personal' ? PERSONAL : findProject(projectKey).id;
  if (targetId === currentBoard) throw err('invalid', 'The task is already on that board. Pick another project.');
  if (trash.some((r) => r.id === taskKey)) throw err('invalid', 'That task is in the trash. Restore it before moving it.');
  const r = rows.find((x) => x.id === taskKey);
  if (!r) throw err('not_found', 'No task with that id.');
  const from = { columns, types, people, fields, taskUpdates };
  const colName = from.columns.find((c) => c.id === r.columnId)?.name.toLowerCase();
  const type = from.types.find((t) => t.id === r.typeId);
  const names = r.assigneeIds.map((pid) => from.people.find((p) => p.id === pid)?.name).filter((n): n is string => !!n);
  const updates = from.taskUpdates.filter((u) => u.taskId === r.id && !u.deleted);
  const values = Object.entries(r.values);
  // Into the target board.
  const back = currentBoard;
  showBoard(targetId);
  const col = columns.find((c) => c.name.toLowerCase() === colName) ?? findCol('Pending') ?? columns[0];
  let typeId: string | null = null;
  if (type) {
    let t = types.find((x) => x.name.toLowerCase() === type.name.toLowerCase());
    if (!t) types.push((t = { id: id('t'), name: type.name, color: type.color, sortKey: String(types.length) }));
    typeId = t.id;
  }
  // A project keeps the assignees who are its members (D123).
  const assigneeIds = names.flatMap((n) => {
    try {
      return personIds([n]);
    } catch {
      return [];
    }
  });
  const members = projectOf(currentBoard)?.members.map((m) => m.personId);
  const copy: Row = {
    ...r, id: id('task'), columnId: col.id, typeId, assigneeIds, values: {}, deleted: false, number: nextNumber(),
    createdByPerson: members?.includes(r.createdByPerson) ? r.createdByPerson : '',
  };
  for (const [fid, v] of values) {
    const f = from.fields.find((x) => x.id === fid);
    const g = f && fields.find((x) => !x.deleted && x.kind === f.kind && x.name.toLowerCase() === f.name.toLowerCase());
    if (f && g) copy.values[g.id] = v;
  }
  place(rows, copy, { kind: 'top' }, (x) => x.columnId === col.id);
  updates.forEach((u) =>
    addUpdate(copy.id, u.text, u.at, u.author, u.kind === 'move' ? { from: u.fromColumn, to: u.toColumn } : undefined, members?.includes(u.authorPerson) ? u.authorPerson : ''),
  );
  const result = view(copy);
  showBoard(back);
  // The original goes to this board's trash.
  toTrash(r);
  return result;
}

function handleProjects(cmd: string, a: Args): unknown {
  switch (cmd) {
    case 'projects_list':
      return listProjects();
    case 'projects_current':
      return listProjects().find((p) => p.current)!;
    case 'projects_set_current': {
      const key = String(a.project);
      const target = key === PERSONAL || key.toLowerCase() === 'personal' ? PERSONAL : account.user ? findProject(key).id : null;
      if (!target) throw err('not_found', 'This computer only has your own board. Sign in to see your projects.');
      showBoard(target);
      return listProjects().find((p) => p.current)!;
    }
    case 'projects_invitations':
      return account.user ? invitations : [];
  }
  needsAccount();
  switch (cmd) {
    case 'projects_create': {
      const name = checkProjectName(a.name);
      const code = checkProjectCode(a.code);
      const icon = checkProjectIcon(a.icon);
      const p: MockProject = {
        id: id('w'), name, code, icon, personal: false, role: 'owner', personId: `person-${ME.id}`, ownerId: ME.id, registered: false,
        members: [member({ userId: ME.id, name: ME.name, email: ME.email }, 'owner', now())], invites: [],
      };
      projects.push(p);
      newBoard(p.id);
      if (scenario !== 'offline') afterSync(() => (p.registered = true), 1500);
      return { ...p, current: false };
    }
    case 'projects_rename': {
      const p = findProject(a.project);
      ownerOnly(p);
      p.name = checkProjectName(a.name, p);
      return { ...p, current: p.id === currentBoard };
    }
    case 'projects_update': {
      const p = findProject(a.project);
      ownerOnly(p);
      const c = a.changes as ProjectChanges;
      const name = c.name !== undefined ? checkProjectName(c.name, p) : p.name;
      const code = c.code !== undefined ? checkProjectCode(c.code, p) : p.code;
      const icon = c.icon !== undefined ? checkProjectIcon(c.icon) : p.icon;
      Object.assign(p, { name, code, icon });
      return { ...p, current: p.id === currentBoard };
    }
    case 'projects_delete': {
      const p = findProject(a.project);
      ownerOnly(p);
      if (!p.registered) {
        dropProject(p.id);
        if (currentBoard === p.id) showBoard(PERSONAL);
        return null;
      }
      online();
      afterSync(() => dropProject(p.id));
      return null;
    }
    case 'projects_invite': {
      const p = findProject(a.project);
      ownerOnly(p);
      if (!p.registered) throw err('invalid', `“${p.name}” has not reached the server yet; a sync was asked for. Try again in a few seconds.`);
      const email = String(a.email ?? '').trim().toLowerCase();
      if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) throw err('invalid', `“${a.email}” is not an email address. Use the address they sign in to Google with.`);
      if (p.members.some((m) => m.email.toLowerCase() === email)) throw err('invalid', `${email} is already a member of “${p.name}”.`);
      online();
      const role = a.role === 'developer' ? 'developer' : 'manager';
      const invite: ProjectInvite = { ...(p.invites.find((i) => i.email === email) ?? { email, invitedAt: now() }), role };
      afterSync(() => (p.invites = [...p.invites.filter((i) => i.email !== email), invite]));
      return { ...invite, emailed: true };
    }
    case 'projects_set_member_role': {
      const p = findProject(a.project);
      ownerOnly(p);
      online();
      const m = p.members.find((x) => x.userId === a.member);
      if (!m) throw err('not_found', `“${a.member}” is not a member of “${p.name}”.`);
      if (m.role === 'owner') throw err('invalid', `${m.name} owns “${p.name}”: the owner's role can't change.`);
      const role = a.role === 'developer' ? 'developer' : 'manager';
      afterSync(() => (p.members = p.members.map((x) => (x === m ? { ...x, role } : x))));
      return null;
    }
    case 'projects_cancel_invite': {
      const p = findProject(a.project);
      ownerOnly(p);
      online();
      afterSync(() => (p.invites = p.invites.filter((i) => i.email !== String(a.email).toLowerCase())));
      return null;
    }
    case 'projects_remove_member': {
      const p = findProject(a.project);
      ownerOnly(p);
      const k = String(a.member).toLowerCase();
      const m = p.members.find((x) => x.userId === a.member || x.email.toLowerCase() === k || x.name.toLowerCase() === k);
      if (!m) throw err('not_found', `“${a.member}” is not a member of “${p.name}”. Members: ${p.members.map((x) => x.name).join(', ')}.`);
      if (m.role === 'owner') throw err('invalid', 'The owner cannot be removed. Delete the project instead.');
      online();
      afterSync(() => (p.members = p.members.filter((x) => x !== m)));
      return null;
    }
    case 'projects_leave': {
      const p = findProject(a.project);
      if (p.role === 'owner') throw err('invalid', `You own “${p.name}”: delete it instead of leaving it.`);
      online();
      afterSync(() => dropProject(p.id));
      return null;
    }
    case 'projects_join': {
      const k = String(a.project).toLowerCase();
      const inv = invitations.find((i) => i.projectId === a.project || i.projectName.toLowerCase() === k);
      if (!inv) throw err('not_found', 'That invitation is no longer pending.');
      online();
      afterSync(() => {
        invitations = invitations.filter((i) => i !== inv);
        projects.push({
          id: inv.projectId, name: inv.projectName, code: 'Q1', icon: emojiIcon(0x1f4c8), personal: false, role: inv.role, personId: `person-${ME.id}`, ownerId: HA.userId, registered: true,
          members: [member(HA, 'owner', inv.invitedAt), member({ userId: ME.id, name: ME.name, email: ME.email }, inv.role, now())], invites: [],
        });
        newBoard(inv.projectId, () => {
          // A developer sees only the tasks assigned to them.
          const [me] = personIds([ME.name]);
          add('Chốt mục tiêu quý', columns[0].id, null, 'Họp đầu quý', [me], { dueDate: dayFromToday(7) });
          if (inv.role !== 'developer') add('Ngân sách quảng cáo', columns[1].id, null, '', personIds(['Phạm Thu Hà']), { ago: DAY });
        });
      }, 1200);
      return null;
    }
    case 'projects_decline':
      online();
      afterSync(() => (invitations = invitations.filter((i) => i.projectId !== a.project && i.projectName !== a.project)));
      return null;
    default:
      throw err('invalid', `Mock backend: unknown command ${cmd}`);
  }
}

/** The boards of the open database: the personal one, and the projects when signed in. */
const boardIds = () => [PERSONAL, ...(account.user ? projects.map((p) => p.id) : [])];
const PRIORITY_WORDS: readonly Priority[] = ['urgent', 'high', 'medium', 'low'];
const checkPriority = (p: string | undefined): Priority | null => {
  const v = (p ?? '').trim().toLowerCase();
  if (!v) return null;
  if (!(PRIORITY_WORDS as readonly string[]).includes(v)) {
    throw err('invalid', `“${p}” is not a priority. Use one of: ${PRIORITY_WORDS.join(', ')}, or leave it empty for none.`);
  }
  return v as Priority;
};
/** `board_list_all_tasks` (My Board): every board's live tasks; a column, type or person matches by name. */
function allTasks(f: TaskFilter): Task[] {
  const nameOf = (key: string | undefined, list: { id: string; name: string }[]) => (key ? (list.find((x) => x.id === key)?.name ?? key) : null);
  const column = nameOf(f.column, columns);
  const type = nameOf(f.taskType, types);
  const person = nameOf(f.assignee, people);
  const wanted = f.projects?.length ? boardIds().filter((b) => f.projects!.includes(b)) : boardIds();
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const q = f.text?.toLowerCase();
  return wanted.flatMap((b) =>
    onBoard(b, () =>
      ordered()
        .filter((r) => !column || same(columns.find((c) => c.id === r.columnId)?.name ?? '', column))
        .filter((r) => !type || same(types.find((t) => t.id === r.typeId)?.name ?? '', type))
        .filter((r) => !person || r.assigneeIds.some((pid) => same(people.find((x) => x.id === pid)?.name ?? '', person)))
        .filter((r) => !f.priority || r.priority === f.priority)
        .filter((r) => !q || r.title.toLowerCase().includes(q) || r.description.toLowerCase().includes(q))
        .map(view),
    ),
  );
}
/** Runs `fn` with board `key` (id or name) as the current one, like the commands that take `project`. */
function onBoard<T>(key: string, fn: () => T): T {
  const k = String(key);
  const target = k === PERSONAL || k.toLowerCase() === 'personal' ? PERSONAL : (needsAccount(), findProject(k).id);
  const back = currentBoard;
  showBoard(target);
  try {
    return fn();
  } finally {
    showBoard(back);
  }
}
const trashBoard = (boardId: string) => {
  const p = projects.find((x) => x.id === boardId);
  return p ? { id: p.id, name: p.name, personal: false, role: p.role } : { id: PERSONAL, name: 'Personal', personal: true, role: 'owner' as const };
};
/** `board_list_trash_all`: every board's trash, newest trashed first. */
const trashAll = () =>
  boardIds()
    .flatMap((b) => onBoard(b, () => trash.map((r) => ({ task: view(r), board: trashBoard(b), trashedAt: trashedAt.get(r.id) ?? r.updatedAt }))))
    .sort((x, y) => y.trashedAt - x.trashedAt || (x.task.id < y.task.id ? -1 : 1));
/** `board_list_field_trash_all`: every board's trashed fields, newest trashed first. */
const fieldTrashAll = () =>
  boardIds()
    .flatMap((b) => onBoard(b, () => fields.filter((f) => f.deleted).map((f) => ({ field: { ...f }, board: trashBoard(b), trashedAt: f.updatedAt }))))
    .sort((x, y) => y.trashedAt - x.trashedAt || (x.field.id < y.field.id ? -1 : 1));
/**
 * `report_activity` (docs/ipc.md → Report), roughly: creations and timeline entries in the range, an edit at a task's
 * `updatedAt` (a minute after its creation or later), and trash moves. Core reads the field stamps instead.
 */
function reportActivity(q: ActivityQuery): Activity {
  if (!(q.to > q.from)) throw err('invalid', 'The end of the range must be after its start.');
  if (q.to - q.from > 366 * DAY + 60 * MIN) throw err('invalid', 'A report covers at most 366 days; pick a shorter range.');
  const inRange = (at: number) => at >= q.from && at < q.to;
  const key = (n: string) => n.split(/\s+/).filter(Boolean).join(' ').toLowerCase();
  const me = account.user ? account.user.name || account.user.email : '';
  const counts = new Map<string, [string, number]>();
  let hidden = 0;
  const wanted = q.projects?.length ? boardIds().filter((b) => q.projects!.includes(b)) : boardIds();
  const boardsOut: BoardActivity[] = [];
  for (const b of wanted) {
    const tasks = onBoard(b, () =>
      [...rows, ...trash].map((r) => {
        const events: ActivityEvent[] = [];
        if (inRange(r.createdAt)) events.push({ kind: 'created', at: r.createdAt, author: r.createdBy });
        for (const u of taskUpdates) {
          if (u.taskId !== r.id || u.deleted || !inRange(u.at)) continue;
          events.push(
            u.kind === 'move'
              ? { kind: 'moved', at: u.at, author: u.author, from: u.fromColumn, to: u.toColumn, done: !!columns.find((c) => c.name === u.toColumn)?.done }
              : { kind: 'update', at: u.at, author: u.author, id: u.id, text: u.text },
          );
        }
        if (inRange(r.updatedAt) && r.updatedAt > r.createdAt + MIN && !events.some((e) => e.at === r.updatedAt)) {
          events.push({ kind: 'edited', at: r.updatedAt, fields: ['description'], customFields: [] });
        }
        const gone = trashedAt.get(r.id);
        if (trash.includes(r) && gone !== undefined && inRange(gone)) events.push({ kind: 'trashed', at: gone });
        events.sort((x, y) => x.at - y.at);
        for (const e of events) {
          if (!('author' in e)) continue;
          const c = counts.get(key(e.author)) ?? [e.author, 0];
          counts.set(key(e.author), [c[0], c[1] + 1]);
        }
        const kept =
          q.author === undefined || q.author === null
            ? events
            : events.filter((e) => {
                if (!('author' in e)) hidden++;
                return 'author' in e && key(e.author) === key(q.author!);
              });
        const c = columns.find((x) => x.id === r.columnId);
        const ty = types.find((x) => x.id === r.typeId);
        return {
          id: r.id, code: codeOf(r), title: r.title, columnName: c?.name ?? '', columnColor: c?.color ?? 'pencil', columnDone: !!c?.done,
          typeName: ty?.name ?? null, typeColor: ty?.color ?? null, deleted: trash.includes(r), events: kept,
        };
      }),
    )
      .filter((t) => t.events.length > 0)
      .sort((x, y) => y.events[y.events.length - 1].at - x.events[x.events.length - 1].at);
    if (tasks.length) {
      const board = trashBoard(b);
      boardsOut.push({ projectId: board.id, name: board.name, code: projects.find((p) => p.id === b)?.code ?? '', tasks });
    }
  }
  const authors = [...counts.entries()]
    .sort(([ka, [, a]], [kb, [, bb]]) => Number(kb === key(me)) - Number(ka === key(me)) || bb - a)
    .map(([, [name]]) => name);
  const all = boardsOut.flatMap((b) => b.tasks);
  const events = all.flatMap((t) => t.events);
  const summary = {
    tasks: all.length,
    done: all.filter((t) => t.events.some((e) => e.kind === 'moved' && e.done)).length,
    created: events.filter((e) => e.kind === 'created').length,
    updates: events.filter((e) => e.kind === 'update').length,
    moves: events.filter((e) => e.kind === 'moved').length,
  };
  return { from: q.from, to: q.to, me, authors, unattributedHidden: hidden, summary, boards: boardsOut };
}

/** `notifications_due`: tasks due on or before `until` on every board, not in a done column. */
function dueTasks(today: string, until: string) {
  const day = /^\d{4}-\d{2}-\d{2}$/;
  if (!day.test(today ?? '') || !day.test(until ?? '')) throw err('invalid', 'today and until must be dates in the format YYYY-MM-DD.');
  return boardIds()
    .flatMap((b, order) =>
      onBoard(b, () =>
        ordered()
          .filter((r) => r.dueDate && r.dueDate <= until && !columns.find((c) => c.id === r.columnId)?.done)
          .map((r) => {
            const c = columns.find((x) => x.id === r.columnId)!;
            const board = trashBoard(b);
            return {
              order,
              task: {
                id: r.id, title: r.title, dueDate: r.dueDate!, startDate: r.startDate,
                when: r.dueDate! < today ? 'overdue' : r.dueDate === today ? 'today' : 'upcoming',
                columnId: c.id, columnName: c.name, columnColor: c.color,
                projectId: board.id, projectName: board.name, personal: board.personal, role: board.role,
              },
            };
          }),
      ),
    )
    .sort((x, y) => (x.task.dueDate < y.task.dueDate ? -1 : x.task.dueDate > y.task.dueDate ? 1 : x.order - y.order))
    .map((x) => x.task);
}

function handle(cmd: string, a: Args): unknown {
  if (cmd.startsWith('account_') || cmd.startsWith('sync_')) return handleAccount(cmd, a);
  if (cmd.startsWith('projects_')) return handleProjects(cmd, a);
  if (cmd.startsWith('drawings_')) return handleDrawings(cmd, a);
  if (cmd === 'board_move_task_to_project') return moveTaskToProject(a.task, a.project, a.from);
  if (cmd === 'board_list_trash_all') return trashAll();
  if (cmd === 'board_list_field_trash_all') return fieldTrashAll();
  if (cmd === 'board_list_all_tasks') return allTasks(a.filter as TaskFilter);
  if (cmd === 'report_activity') return reportActivity(a.query);
  if (cmd === 'notifications_due') return dueTasks(a.today, a.until);
  if (cmd === 'notifications_general') return generalList();
  if (cmd === 'notifications_mark_read') {
    const ids: string[] | null = a.ids ?? null;
    general.forEach((n) => (n.read ||= !ids || ids.includes(n.id)));
    return null;
  }
  // My Board and the Trash view act on a task of any board.
  if (a.project && cmd.startsWith('board_')) {
    return onBoard(a.project, () => handle(cmd, { ...a, project: undefined }));
  }
  switch (cmd) {
    case 'board_list_columns':
      return columns.map(colView);
    case 'board_list_tasks': {
      const f = a.filter as TaskFilter;
      const q = f.text?.trim().toLowerCase();
      // A code (`WEB-11`, `#11`) or the number alone finds its task, as core.
      const prefix = projectOf(currentBoard)?.code.toLowerCase();
      const digits = q && (prefix && q.startsWith(`${prefix}-`) ? q.slice(prefix.length + 1) : q.replace(/^#/, ''));
      const number = digits && /^\d+$/.test(digits) ? Number(digits) : null;
      return ordered()
        .filter((r) => !f.taskType || r.typeId === f.taskType)
        .filter((r) => !f.assignee || r.assigneeIds.includes(f.assignee))
        .filter((r) => !f.priority || r.priority === f.priority)
        .filter((r) => !q || r.title.toLowerCase().includes(q) || r.description.toLowerCase().includes(q) || (number !== null && r.number === number))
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
      const startDate = parseDate('Start date', input.startDate);
      const dueDate = parseDate('Due date', input.dueDate);
      checkOrder(startDate, dueDate);
      const col = findCol(input.column ?? 'Pending') ?? columns[0];
      const r: Row = {
        id: id('task'), title: input.title.trim(), columnId: col.id, typeId: input.taskType ? (findType(input.taskType)?.id ?? null) : null,
        source: input.source ?? '', description: input.description ?? '', assigneeIds: personIds(input.assignees ?? []),
        sortKey: '', startDate, dueDate, priority: checkPriority(input.priority), values: {}, createdAt: now(), updatedAt: now(), deleted: false,
        number: nextNumber(), sourceDetail: input.sourceDetail?.trim() ? input.sourceDetail : '', createdBy: actor()[0], createdByPerson: actor()[1],
      };
      place(rows, r, input.position ?? { kind: 'top' }, (x) => x.columnId === col.id);
      return view(r);
    }
    case 'board_update_task': {
      const r = rows.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      const p = a.patch as TaskPatch;
      // Validate everything before changing anything.
      const startDate = p.startDate !== undefined ? parseDate('Start date', p.startDate) : r.startDate;
      const dueDate = p.dueDate !== undefined ? parseDate('Due date', p.dueDate) : r.dueDate;
      checkOrder(startDate, dueDate);
      const priority = p.priority !== undefined ? checkPriority(p.priority) : r.priority;
      r.startDate = startDate;
      r.dueDate = dueDate;
      r.priority = priority;
      if (p.title !== undefined) r.title = p.title;
      if (p.taskType !== undefined) r.typeId = p.taskType ? (findType(p.taskType)?.id ?? null) : null;
      if (p.source !== undefined) r.source = p.source;
      if (p.description !== undefined) r.description = p.description;
      if (p.sourceDetail !== undefined) r.sourceDetail = p.sourceDetail.trim() ? p.sourceDetail : '';
      if (p.assignees) r.assigneeIds = personIds(p.assignees, r.assigneeIds);
      r.updatedAt = now();
      return view(r);
    }
    case 'board_move_task': {
      const r = rows.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      if (a.column) {
        const to = findCol(a.column)!;
        if (to.id !== r.columnId) recordMove(r.id, columns.find((c) => c.id === r.columnId)?.name ?? '', to.name);
        r.columnId = to.id;
      }
      place(rows, r, a.position, (x) => x.columnId === r.columnId && x !== r);
      return view(r);
    }
    case 'board_delete_task': {
      const r = rows.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      toTrash(r);
      return view(r);
    }
    case 'board_restore_task': {
      const i = trash.findIndex((x) => x.id === a.task);
      if (i < 0) throw err('not_found', 'No task with that id in the trash.');
      const [r] = trash.splice(i, 1);
      r.deleted = false;
      trashedAt.delete(r.id);
      place(rows, r, { kind: 'top' }, (x) => x.columnId === r.columnId);
      return view(r);
    }
    case 'board_purge_task': {
      const i = trash.findIndex((x) => x.id === a.task);
      if (i < 0) throw err('not_found', 'Only tasks in the trash can be deleted for good.');
      trash.splice(i, 1);
      return null;
    }
    case 'board_list_trash':
      return trash.map(view);
    case 'board_empty_trash': {
      const n = trash.length;
      trash.length = 0;
      return n;
    }
    case 'board_create_column': {
      const c = { id: id('c'), name: a.name, color: (a.color ?? 'pencil') as Color, sortKey: '', done: false, createdAt: now(), updatedAt: now() };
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
    case 'board_set_column_done': {
      const c = findCol(a.column);
      if (!c) throw err('not_found', 'No column with that id or name.');
      c.done = !!a.done;
      c.updatedAt = now();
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
    case 'board_list_people': {
      const members = projectOf(currentBoard)?.members.map((m) => m.personId);
      return people.map((p) => (members ? { ...p, member: members.includes(p.id) } : p));
    }
    case 'board_list_sources':
      return [...new Set(rows.map((r) => r.source).filter(Boolean))];
    case 'board_list_fields':
      return fields.filter((f) => a.includeDeleted || !f.deleted);
    case 'board_create_field': {
      const input = a.input as NewField;
      if (fields.filter((f) => !f.deleted).length >= FIELD_LIMIT) {
        throw err('invalid', `A board can have up to ${FIELD_LIMIT} fields. Delete one you no longer use first.`);
      }
      const f = field(id('f'), checkFieldName(input.name), input.kind, false, (input.options ?? []).map((o) => ({ id: id('o'), ...o })));
      fields.push(f);
      return f;
    }
    case 'board_update_field': {
      const f = findField(a.field);
      const c = a.changes as FieldChanges;
      const name = c.name !== undefined ? checkFieldName(c.name, f) : f.name;
      if (c.options) f.options = c.options.map((o) => ({ id: o.id ?? id('o'), name: o.name.trim(), color: o.color }));
      if (c.showOnCard !== undefined) f.showOnCard = c.showOnCard;
      f.name = name;
      f.updatedAt = now();
      return f;
    }
    case 'board_move_field': {
      const f = findField(a.field);
      place(fields, f, a.position, () => true);
      return f;
    }
    case 'board_delete_field': {
      const f = findField(a.field);
      f.deleted = true;
      f.updatedAt = now();
      return null;
    }
    case 'board_purge_field': {
      const f = findField(a.field);
      if (!f.deleted) throw err('invalid', `The field "${f.name}" is not in the trash. Delete it first; only fields in the trash can be deleted for good.`);
      fields.splice(fields.indexOf(f), 1);
      for (const r of [...rows, ...trash]) delete r.values[f.id];
      return null;
    }
    case 'board_restore_field': {
      const f = findField(a.field);
      checkFieldName(f.name, f);
      f.deleted = false;
      return f;
    }
    case 'board_set_field_value': {
      const r = rows.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      const f = findField(a.field);
      if (f.deleted) throw err('invalid', `The field “${f.name}” is deleted. Restore it first.`);
      const v = checkValue(f, a.value as FieldValue);
      if (v === null) delete r.values[f.id];
      else r.values[f.id] = v;
      r.updatedAt = now();
      return v;
    }
    case 'board_list_task_updates': {
      const r = rows.find((x) => x.id === a.task) ?? trash.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      return taskUpdates
        .filter((u) => u.taskId === r.id && !u.deleted)
        .sort((x, y) => y.at - x.at || y.createdAt - x.createdAt)
        .map(updateView);
    }
    case 'board_add_task_update': {
      const r = rows.find((x) => x.id === a.task);
      if (!r) throw err('not_found', 'No task with that id.');
      const text = checkUpdateText(a.text);
      const at = a.at === undefined || a.at === null ? now() : checkAt(a.at);
      const [author, authorPerson] = actor();
      return updateView(addUpdate(r.id, text, at, author, undefined, authorPerson));
    }
    case 'board_update_task_update': {
      const u = findUpdate(a.update);
      checkWritten(u);
      const text = a.text === undefined || a.text === null ? u.text : checkUpdateText(a.text);
      const at = a.at === undefined || a.at === null ? u.at : checkAt(a.at);
      Object.assign(u, { text, at, updatedAt: now() });
      return updateView(u);
    }
    case 'board_delete_task_update': {
      const u = findUpdate(a.update);
      checkWritten(u);
      u.deleted = true;
      return null;
    }
    case 'board_restore_task_update': {
      const u = findUpdate(a.update);
      u.deleted = false;
      return updateView(u);
    }
    case 'search': {
      // The preview finds drawings only; tasks and notes are not searched here.
      const q = a.query as { text: string; kinds?: SearchKind[]; limit?: number };
      if (q.kinds?.length && !q.kinds.includes('drawing')) return [];
      return searchDrawings(q.text)
        .sort((x, y) => x.rank - y.rank)
        .slice(0, q.limit ?? 50)
        .map((h) => h.hit);
    }
    case 'settings_get':
      return settings.get(a.key) ?? null;
    case 'settings_set':
      settings.set(a.key, a.value);
      return null;
    case 'app_set_locale':
      return null;
    case 'background_get':
      return background;
    case 'background_set': {
      const changes = (a.settings ?? {}) as BackgroundChanges;
      for (const key of ['runInBackground', 'autostart', 'notifyGeneral', 'notifyInvitations', 'notifyDue'] as const) {
        if (typeof changes[key] === 'boolean') background[key] = changes[key];
      }
      return background;
    }
    case 'app_take_open_request': {
      // `?link=<project id>` in the preview's address: the link the app was started with, taken once.
      const link = linkOnce;
      linkOnce = null;
      return link;
    }
    case 'app_info':
      return {
        version: VERSION,
        dbPath: '/home/me/.local/share/workdesk/workdesk.db',
        mcp: { command: '/opt/Workdesk App/workdesk-mcp', args: ['--db', '/home/me/.local/share/workdesk/workdesk.db'] },
        platform: 'linux',
      };
    case 'update_support':
      return updateReady
        ? { supported: true, currentVersion: VERSION, reason: null }
        : { supported: false, currentVersion: VERSION, reason: "Development builds don't update themselves. Install a release build to get updates." };
    // `?update`: the first automatic check (~10 s after start) finds 0.2.0 and "downloads" it.
    case 'update_check':
      return updateReady ? { version: '0.2.0', currentVersion: VERSION, date: now(), notes: 'Notifications and one Trash for everything.' } : null;
    case 'update_download':
      return '0.2.0';
    case 'update_install':
      return null;
    case 'plugin:opener|open_url':
      window.open(a.url, '_blank', 'noopener');
      return null;
    default:
      throw err('invalid', `Mock backend: unknown command ${cmd}`);
  }
}

if (scenario === 'signedin') {
  account.user = ME;
  account.known = true;
  account.lastSyncAt = now();
}
if (scenario === 'empty') {
  columns.length = 0;
  rows.length = 0;
  notes.length = 0;
  noteTrash.length = 0;
  drawings = [];
  drawingElements = [];
}

export function installMockBackend() {
  mockIPC(
    async (cmd, payload) => {
      if (scenario === 'slow') await new Promise((r) => setTimeout(r, 4000));
      if (scenario === 'error' && (cmd.startsWith('board_list') || cmd.startsWith('notes_list') || cmd.startsWith('drawings_list'))) {
        throw err('storage', 'The database file is locked by another program. Close it and try again.');
      }
      // Copy results so the UI never shares objects with the "database".
      return structuredClone(await handle(cmd, (payload ?? {}) as Args));
    },
    { shouldMockEvents: true },
  );
  console.info('[workdesk] Running with the in-memory mock backend (browser preview).');
}
