// My Board (the personal board showing every board's tasks), the right-click menu of a card, priorities, and a
// project's code and icon (DECISIONS D88–D92).
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { Column, Task } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { useBoard, displayColumnId } = await import('./store');
const { useProjects } = await import('@/stores/projects');
const { useAccount } = await import('@/stores/account');
const { useApp } = await import('@/stores/app');
const { useToasts } = await import('@/stores/toasts');
const { BoardModule } = await import('./BoardModule');
const { Toaster } = await import('@/components/ui/Toaster');
const { suggestCode } = await import('./components/NewProjectDialog');

const ROCKET = String.fromCodePoint(0x1f680);

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useBoard.setState(useBoard.getInitialState(), true);
  useProjects.setState(useProjects.getInitialState(), true);
  useAccount.setState(useAccount.getInitialState(), true);
  useApp.setState(useApp.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

/** The columns of "Website relaunch": Inprocess as on My Board (another id), "Review" that My Board lacks, a done one. */
const webColumns: Column[] = [
  { ...fx.columns[0], id: 'w-c1', name: 'Pending' },
  { ...fx.columns[1], id: 'w-c2', name: 'inprocess' },
  { ...fx.columns[1], id: 'w-c3', name: 'Review', color: 'yellow' },
  { ...fx.columns[2], id: 'w-c4', name: 'Shipped', done: true },
];
const webTask = (id: string, title: string, column: Column, over: Partial<Task> = {}): Task => ({
  ...fx.tasks[1],
  id,
  title,
  projectId: 'w-web',
  columnId: column.id,
  columnName: column.name,
  typeId: null,
  typeName: null,
  typeColor: null,
  assignees: [],
  ...over,
});

/** Signed in, on My Board, with "Website relaunch" holding three tasks. */
async function renderMyBoard() {
  useAccount.setState({ status: fx.signedIn });
  mockApi.projectsList.mockResolvedValue(fx.accountBoards());
  mockApi.boardListColumns.mockImplementation(async (project?: string) => (project === 'w-web' ? webColumns : project ? [] : fx.columns));
  mockApi.boardListAllTasks.mockResolvedValue([
    ...fx.tasks,
    webTask('w1', 'Trang chủ mới', webColumns[1], { priority: 'urgent' }),
    webTask('w2', 'Duyệt nội dung', webColumns[2]),
    webTask('w3', 'Đã phát hành', webColumns[3]),
  ]);
  render(
    <>
      <BoardModule />
      <Toaster />
    </>,
  );
  await screen.findByText('Trang chủ mới');
}

const column = (name: string) => screen.getByRole('region', { name });
const cardOf = (title: string) => screen.getByText(title).closest('[data-task-id]') as HTMLElement;

describe('My Board', () => {
  it('shows every board: a project task under the column of the same name, else done / first, with its icon', async () => {
    await renderMyBoard();
    expect(mockApi.boardListTasks).not.toHaveBeenCalled();
    expect(within(column('Inprocess')).getByText('Trang chủ mới')).toBeInTheDocument();
    // No "Review" on My Board: the first column. "Shipped" is a done column: My Board's done one.
    expect(within(column('Pending')).getByText('Duyệt nội dung')).toBeInTheDocument();
    expect(within(column('Done')).getByText('Đã phát hành')).toBeInTheDocument();
    // The project's icon first on its cards, named for screen readers; none on My Board's own.
    expect(within(cardOf('Trang chủ mới')).getByText(ROCKET)).toBeInTheDocument();
    expect(within(cardOf('Trang chủ mới')).getByText('On Website relaunch')).toBeInTheDocument();
    expect(within(cardOf('Sửa lỗi tiếng Việt')).queryByText(/^On /)).toBeNull();
    // Its priority: a pennant alone (no word), named for screen readers.
    expect(within(cardOf('Trang chủ mới')).getByRole('img', { name: 'Priority: Urgent' })).toBeInTheDocument();
    expect(within(cardOf('Trang chủ mới')).queryByText('Urgent')).toBeNull();
  });

  it('filters by board', async () => {
    await renderMyBoard();
    fireEvent.change(screen.getByRole('combobox', { name: 'Filter by board' }), { target: { value: 'w-web' } });
    await waitFor(() => expect(mockApi.boardListAllTasks).toHaveBeenLastCalledWith({ projects: ['w-web'] }));
    const options = within(screen.getByRole('combobox', { name: 'Filter by board' })).getAllByRole('option').map((o) => o.textContent);
    expect(options).toEqual(['All boards', 'My board', 'Website relaunch (WEB)', 'Nhóm thiết kế (DSN)']);
  });

  it("acts on a project's task on its own board: the panel, a move, the trash", async () => {
    await renderMyBoard();
    fireEvent.click(screen.getByText('Trang chủ mới'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Priority' }), { target: { value: 'low' } });
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('w1', { priority: 'low' }, 'w-web'));
    expect(mockApi.boardListTaskUpdates).toHaveBeenCalledWith('w1', 'w-web');

    // Dropped (here: asked for) into a My Board column: its own column of that name.
    mockApi.boardMoveTask.mockResolvedValueOnce(webTask('w1', 'Trang chủ mới', webColumns[0]));
    await act(() => useBoard.getState().moveTask('w1', 'c1', ['w1']));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('w1', 'w-c1', { kind: 'top' }, 'w-web');
    // A column its board lacks: refused, and said so.
    await act(() => useBoard.getState().moveTask('w2', 'c2', ['w2']));
    await act(() => useBoard.getState().moveTask('w1', 'c2', ['w1']));
    expect(mockApi.boardMoveTask).toHaveBeenLastCalledWith('w1', 'w-c2', { kind: 'top' }, 'w-web');
    act(() => {
      useBoard.setState({ columns: [...fx.columns, { ...fx.columns[0], id: 'c9', name: 'Blocking' }] });
    });
    const calls = mockApi.boardMoveTask.mock.calls.length;
    await act(() => useBoard.getState().moveTask('w2', 'c9', ['w2']));
    expect(mockApi.boardMoveTask.mock.calls.length).toBe(calls);
    expect(useToasts.getState().toasts.at(-1)?.description).toBe(
      '“Website relaunch” has no column “Blocking”. Right-click the card and pick one of its own columns.',
    );

    await act(() => useBoard.getState().deleteTask('w2'));
    expect(mockApi.boardDeleteTask).toHaveBeenCalledWith('w2', 'w-web');
  });
});

describe('the right-click menu of a card', () => {
  async function openMenuOf(title: string) {
    fireEvent.contextMenu(cardOf(title), { clientX: 40, clientY: 50 });
    return screen.findByRole('menu', { name: `Actions for “${title}”` });
  }

  it('opens the task, moves it to a column of its own board, to another project, or to the trash', async () => {
    await renderMyBoard();
    let menu = await openMenuOf('Sửa lỗi tiếng Việt');
    expect(within(menu).getAllByRole('menuitem').map((m) => m.textContent)).toEqual(['Open', 'Move to column', 'Move to project', 'Move to trash']);
    expect(within(menu).getByRole('menuitem', { name: 'Open' })).toHaveFocus();
    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Open' }));
    expect(screen.queryByRole('menu')).toBeNull();
    expect(useBoard.getState().selectedId).toBe('k1');

    // Its own board's columns, the current one off; for a project's task, its project's.
    menu = await openMenuOf('Trang chủ mới');
    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Move to column' }));
    const columns = within(menu).getByRole('menu', { name: 'Move to column' });
    expect(within(columns).getAllByRole('menuitem').map((m) => m.textContent)).toEqual(['Pending', 'inprocessCurrent column', 'Review', 'Shipped']);
    expect(within(columns).getByRole('menuitem', { name: /^inprocess/ })).toBeDisabled();
    fireEvent.click(within(columns).getByRole('menuitem', { name: 'Review' }));
    await waitFor(() => expect(mockApi.boardMoveTask).toHaveBeenCalledWith('w1', 'w-c3', { kind: 'top' }, 'w-web'));

    // Every other board.
    menu = await openMenuOf('Sửa lỗi tiếng Việt');
    fireEvent.mouseEnter(within(menu).getByRole('menuitem', { name: 'Move to project' }));
    const boards = within(menu).getByRole('menu', { name: 'Move to project' });
    expect(within(boards).getAllByRole('menuitem').map((m) => m.textContent)).toEqual([`${ROCKET}Website relaunch`, 'DSNNhóm thiết kế']);
    fireEvent.click(within(boards).getByRole('menuitem', { name: /Nhóm thiết kế/ }));
    await waitFor(() => expect(mockApi.boardMoveTaskToProject).toHaveBeenCalledWith('k1', 'w-design'));

    const id = cardOf('Kéo thả thẻ').dataset.taskId;
    menu = await openMenuOf('Kéo thả thẻ');
    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Move to trash' }));
    await waitFor(() => expect(mockApi.boardDeleteTask).toHaveBeenCalledWith(id));
  });

  it('works from the keyboard: Shift+F10 opens, arrows walk, → opens a submenu, Escape closes', async () => {
    await renderMyBoard();
    const card = cardOf('Sửa lỗi tiếng Việt');
    card.focus();
    fireEvent.keyDown(card, { key: 'F10', shiftKey: true });
    const menu = await screen.findByRole('menu', { name: 'Actions for “Sửa lỗi tiếng Việt”' });
    expect(within(menu).getByRole('menuitem', { name: 'Open' })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
    expect(within(menu).getByRole('menuitem', { name: 'Move to column' })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight' });
    const columns = within(menu).getByRole('menu', { name: 'Move to column' });
    await waitFor(() => expect(within(columns).getByRole('menuitem', { name: /Inprocess/ })).toHaveFocus());
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(within(menu).queryByRole('menu', { name: 'Move to column' })).toBeNull();
    expect(within(menu).getByRole('menuitem', { name: 'Move to column' })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
    expect(card).toHaveFocus();
  });

  it('a press outside closes it; no "Move to project" in the local profile', async () => {
    useAccount.setState({ status: fx.signedOut });
    render(<BoardModule />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    const menu = await openMenuOf('Sửa lỗi tiếng Việt');
    expect(within(menu).queryByRole('menuitem', { name: 'Move to project' })).toBeNull();
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole('menu')).toBeNull();
  });
});

describe('the task panel', () => {
  it('keeps Move to project and Move to trash at its foot, and the column as its Status', async () => {
    await renderMyBoard();
    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    expect(within(panel).getByRole('combobox', { name: 'Status' })).toHaveValue('c1');
    expect(within(panel).getByRole('button', { name: 'Move to project…' })).toBeInTheDocument();
    expect(within(panel).getByRole('button', { name: 'Move to trash' })).toBeInTheDocument();
    // Priority: none, then saved as chosen.
    // (The fixtures' board also has a custom select field named "Priority": the built-in one is the native select.)
    const priority = within(panel).getByRole('combobox', { name: 'Priority' });
    expect(priority).toHaveValue('');
    fireEvent.change(priority, { target: { value: 'high' } });
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { priority: 'high' }));
  });
});

describe("a project's code and icon", () => {
  it('suggests a code from the name', () => {
    expect(suggestCode('Website relaunch')).toBe('WR');
    expect(suggestCode('Marketing')).toBe('MARK');
    expect(suggestCode('  Chuyến đi Đà Lạt ')).toBe('CDDL');
    expect(suggestCode('A')).toBe('');
    expect(suggestCode('2026 plan')).toBe('');
    expect(suggestCode('Q1 plan')).toBe('QP');
  });

  it('the owner changes them in Settings; each change is saved at once', async () => {
    await renderMyBoard();
    act(() => void useProjects.getState().switchTo('w-web'));
    await waitFor(() => expect(within(screen.getByRole('heading', { level: 1 })).getByRole('button')).toHaveTextContent('Website relaunch'));
    fireEvent.click(within(screen.getByRole('heading', { level: 1 })).getByRole('button'));
    fireEvent.click(within(await screen.findByRole('dialog', { name: 'Boards' })).getByRole('button', { name: 'Settings…' }));
    const dialog = await screen.findByRole('dialog', { name: '“Website relaunch” settings' });

    const code = within(dialog).getByLabelText('Code');
    expect(code).toHaveValue('WEB');
    fireEvent.change(code, { target: { value: 'site' } });
    fireEvent.blur(code);
    await waitFor(() => expect(mockApi.projectsUpdate).toHaveBeenCalledWith('w-web', { code: 'SITE' }));

    const star = String.fromCodePoint(0x2b50);
    fireEvent.click(within(dialog).getByRole('button', { name: `Use ${star}` }));
    await waitFor(() => expect(mockApi.projectsUpdate).toHaveBeenCalledWith('w-web', { icon: `emoji:${star}` }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove icon' }));
    await waitFor(() => expect(mockApi.projectsUpdate).toHaveBeenLastCalledWith('w-web', { icon: '' }));
  });
});

describe('displayColumnId', () => {
  it('same name (trimmed, any case) → that column; else a done one → the first done column; else the first', () => {
    const mine = fx.columns;
    expect(displayColumnId({ columnId: 'x', columnName: '  DONE ' }, mine, [])).toBe('c3');
    expect(displayColumnId({ columnId: 'x', columnName: 'Shipped' }, mine, [{ ...mine[2], id: 'x', done: true }])).toBe('c3');
    expect(displayColumnId({ columnId: 'x', columnName: 'Review' }, mine, [{ ...mine[0], id: 'x' }])).toBe('c1');
  });
});
