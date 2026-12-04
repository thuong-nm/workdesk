import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useBoard } = await import('./store');
const { useApp } = await import('@/stores/app');
const { useToasts } = await import('@/stores/toasts');
const { BoardModule } = await import('./BoardModule');
const { App } = await import('@/App');
const mocks = await import('@/test/mockApi');
const { Toaster } = await import('@/components/ui/Toaster');
const { formatDay, formatDayLong } = await import('@/lib/dates');

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useBoard.setState(useBoard.getInitialState(), true);
  useApp.setState(useApp.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

async function renderBoard() {
  const utils = render(<BoardModule />);
  await screen.findByText('Sửa lỗi tiếng Việt');
  return utils;
}

const column = (name: string) => screen.getByRole('region', { name });

describe('board', () => {
  it('renders the seeded columns and cards (title, type badge, source, initials)', async () => {
    await renderBoard();
    expect(screen.getByRole('heading', { name: 'Pending' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Inprocess' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Done' })).toBeInTheDocument();

    const pending = column('Pending');
    expect(within(pending).getByText('Sửa lỗi tiếng Việt')).toBeInTheDocument();
    expect(within(pending).getByText('Bug')).toBeInTheDocument();
    expect(within(pending).getByText('github.com/example/workdesk/issues/12')).toBeInTheDocument();
    expect(within(pending).getByText('ĐT')).toBeInTheDocument();
    expect(within(pending).getByText('Họp tuần')).toBeInTheDocument();

    const inprocess = column('Inprocess');
    expect(within(inprocess).getByText('Kéo thả thẻ')).toBeInTheDocument();
    expect(within(inprocess).getByText('Họp')).toBeInTheDocument();
    expect(within(inprocess).getByText('NA')).toBeInTheDocument();
    // Description stays in the detail panel.
    expect(screen.queryByText('Mô tả')).toBeNull();
    // Empty column hint.
    expect(within(column('Done')).getByText('Nothing here yet')).toBeInTheDocument();
  });

  it('a card takes the wash of its column colour; pencil columns keep plain paper', async () => {
    await renderBoard();
    const card = (title: string) => screen.getByText(title).closest('[data-task-id]');
    expect(card('Kéo thả thẻ')).toHaveClass('bg-tint-blue');
    expect(card('Sửa lỗi tiếng Việt')).toHaveClass('bg-surface');
    expect(card('Sửa lỗi tiếng Việt')).not.toHaveClass('bg-tint-blue');
  });

  it('shows a loading state, then an error state with retry', async () => {
    mockApi.boardListColumns.mockRejectedValueOnce({ code: 'storage', message: 'The database file is locked.' });
    render(<BoardModule />);
    expect(screen.getByRole('status')).toHaveTextContent('Sharpening the pencils…');
    expect(await screen.findByRole('alert')).toHaveTextContent('The database file is locked.');
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('Sửa lỗi tiếng Việt')).toBeInTheDocument();
  });

  it('shows the empty state when there are no columns', async () => {
    mockApi.boardListColumns.mockResolvedValue([]);
    mockApi.boardListTasks.mockResolvedValue([]);
    render(<BoardModule />);
    expect(await screen.findByText('A blank page. Draw your first column.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Add column' })).toBeInTheDocument();
  });

  it('quick create from a column "+" requires a title and creates in that column, on top', async () => {
    await renderBoard();
    fireEvent.click(screen.getByRole('button', { name: 'Add a task to Inprocess' }));
    const dialog = await screen.findByRole('dialog', { name: 'New task' });
    expect(within(dialog).getByLabelText('Column')).toHaveValue('c2');

    fireEvent.click(within(dialog).getByRole('button', { name: 'Create task' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Give the task a title.');
    expect(mockApi.boardCreateTask).not.toHaveBeenCalled();

    await userEvent.type(within(dialog).getByLabelText('Title'), 'Gọi điện cho An');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create task' }));
    await waitFor(() =>
      expect(mockApi.boardCreateTask).toHaveBeenCalledWith({ title: 'Gọi điện cho An', column: 'c2', position: { kind: 'top' } }),
    );
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'New task' })).toBeNull());
  });

  it('the C key opens the create form on the Pending column, but not while typing', async () => {
    await renderBoard();
    const search = screen.getByRole('searchbox', { name: 'Search tasks' });
    search.focus();
    fireEvent.keyDown(search, { key: 'c' });
    expect(screen.queryByRole('dialog', { name: 'New task' })).toBeNull();

    search.blur();
    fireEvent.keyDown(document.body, { key: 'c' });
    const dialog = await screen.findByRole('dialog', { name: 'New task' });
    expect(within(dialog).getByLabelText('Column')).toHaveValue('c1');
    await userEvent.type(within(dialog).getByLabelText('Title'), 'Task from C');
    fireEvent.submit(within(dialog).getByLabelText('Title').closest('form')!);
    await waitFor(() =>
      expect(mockApi.boardCreateTask).toHaveBeenCalledWith({ title: 'Task from C', column: 'c1', position: { kind: 'top' } }),
    );
  });

  it('the detail panel autosaves on blur with only the changed field', async () => {
    await renderBoard();
    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });

    const source = within(panel).getByLabelText('Source');
    fireEvent.focus(source);
    fireEvent.blur(source); // unchanged → no save
    expect(mockApi.boardUpdateTask).not.toHaveBeenCalled();

    const title = within(panel).getByLabelText('Title');
    fireEvent.focus(title);
    fireEvent.change(title, { target: { value: 'Sửa lỗi hiển thị tiếng Việt' } });
    expect(mockApi.boardUpdateTask).not.toHaveBeenCalled();
    fireEvent.blur(title);
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { title: 'Sửa lỗi hiển thị tiếng Việt' }));
    expect(mockApi.boardUpdateTask).toHaveBeenCalledTimes(1);

    // The URL source gets an "open link" button that goes through the opener.
    fireEvent.click(within(panel).getByRole('button', { name: 'Open link' }));
    expect(mockApi.openUrl).toHaveBeenCalledWith('https://github.com/example/workdesk/issues/12');

    // Escape closes the panel.
    fireEvent.keyDown(document.body, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('complementary', { name: 'Task details' })).toBeNull());
  });

  it('adds an assignee by typing a new name (people kept by id, a new one by name) and moves to the trash', async () => {
    await renderBoard();
    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    const input = within(panel).getByLabelText('Assignees');
    await userEvent.type(input, 'Trần Bình{Enter}');
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { assignees: ['p1', 'Trần Bình'] }));

    fireEvent.click(within(panel).getByRole('button', { name: 'Move to trash' }));
    await waitFor(() => expect(mockApi.boardDeleteTask).toHaveBeenCalledWith('k1'));
    await waitFor(() => expect(screen.queryByText('Sửa lỗi tiếng Việt')).toBeNull());

    // Undo puts it back on the board it was deleted from.
    const undo = useToasts.getState().toasts.at(-1)!;
    expect(undo.action?.label).toBe('Undo');
    act(() => undo.action!.onClick());
    await waitFor(() => expect(mockApi.boardRestoreTask).toHaveBeenCalled());
    expect(mockApi.boardRestoreTask.mock.calls[0][0]).toBe('k1');
  });

  it('"Done column" in the column menu: its tasks send no due-date reminders, and its header has a check mark', async () => {
    await renderBoard();
    const done = screen.getByRole('region', { name: 'Done' });
    expect(within(done).getByText('Done column: no due-date reminders')).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'Pending' })).queryByText('Done column: no due-date reminders')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Actions for Pending' }));
    const menu = await screen.findByRole('dialog', { name: 'Actions for Pending' });
    expect(within(menu).getByText('Tasks here are finished: no due-date reminders.')).toBeInTheDocument();
    const toggle = within(menu).getByRole('switch', { name: 'Done column' });
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(toggle);
    await waitFor(() => expect(mockApi.boardSetColumnDone).toHaveBeenCalledWith('c1', true));
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    expect(within(screen.getByRole('region', { name: 'Pending' })).getByText('Done column: no due-date reminders')).toBeInTheDocument();

    // Refused: back as it was.
    mockApi.boardSetColumnDone.mockRejectedValueOnce({ code: 'storage', message: 'Disk full.' });
    fireEvent.click(toggle);
    await waitFor(() => expect(useToasts.getState().toasts.map((t) => t.description)).toContain('Disk full.'));
    expect(toggle).toHaveAttribute('aria-checked', 'true');
  });

  it('deleting a non-empty column asks which column gets its tasks', async () => {
    await renderBoard();
    fireEvent.click(screen.getByRole('button', { name: 'Actions for Pending' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete column' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete “Pending”?' });
    expect(within(dialog).getByText('It still has 2 tasks. Move them to:')).toBeInTheDocument();
    fireEvent.change(within(dialog).getByRole('combobox'), { target: { value: 'c3' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete column' }));
    await waitFor(() => expect(mockApi.boardDeleteColumn).toHaveBeenCalledWith('c1', 'c3'));
  });

  it('deleting an empty column does not ask for a target', async () => {
    await renderBoard();
    fireEvent.click(screen.getByRole('button', { name: 'Actions for Done' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete column' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete “Done”?' });
    expect(within(dialog).queryByRole('combobox')).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete column' }));
    await waitFor(() => expect(mockApi.boardDeleteColumn).toHaveBeenCalledWith('c3', undefined));
  });

  it('search (debounced) and filters go through board_list_tasks', async () => {
    await renderBoard();
    mockApi.boardListTasks.mockClear();
    const search = screen.getByRole('searchbox', { name: 'Search tasks' });
    fireEvent.change(search, { target: { value: 'k' } });
    fireEvent.change(search, { target: { value: 'kéo' } });
    expect(mockApi.boardListTasks).not.toHaveBeenCalled(); // debounced
    await waitFor(() => expect(mockApi.boardListTasks).toHaveBeenCalledWith({ text: 'kéo' }));
    expect(mockApi.boardListTasks).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByText('Sửa lỗi tiếng Việt')).toBeNull());
    expect(screen.getByText('Kéo thả thẻ')).toBeInTheDocument();

    fireEvent.change(screen.getByRole('combobox', { name: 'Filter by type' }), { target: { value: 't2' } });
    await waitFor(() => expect(mockApi.boardListTasks).toHaveBeenLastCalledWith({ text: 'kéo', taskType: 't2' }));
    fireEvent.change(screen.getByRole('combobox', { name: 'Filter by assignee' }), { target: { value: 'p2' } });
    await waitFor(() => expect(mockApi.boardListTasks).toHaveBeenLastCalledWith({ text: 'kéo', taskType: 't2', assignee: 'p2' }));

    // Nothing matches → designed empty state with a way out.
    mockApi.boardListTasks.mockResolvedValueOnce([]);
    fireEvent.change(search, { target: { value: 'zzz' } });
    expect(await screen.findByText('Nothing on this page matches.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
    await waitFor(() => expect(mockApi.boardListTasks).toHaveBeenLastCalledWith({}));
  });

  it('has no trash of its own: deleted tasks are in the app’s Trash view', async () => {
    await renderBoard();
    expect(screen.queryByRole('button', { name: 'Trash' })).toBeNull();
    expect(screen.queryByRole('navigation', { name: 'Board view' })).toBeNull();
    expect(mockApi.boardListTrash).not.toHaveBeenCalled();
  });
});

describe('move failures', () => {
  beforeEach(() => useBoard.setState({ sort: 'manual' }));

  it('reverts an optimistic move and shows the error', async () => {
    await renderBoard();
    mockApi.boardMoveTask.mockRejectedValueOnce({ code: 'storage', message: 'Disk full.' });
    await act(() => useBoard.getState().moveTask('k2', 'c3', ['k2']));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('k2', 'c3', { kind: 'bottom' });
    expect(within(column('Pending')).getByText('Viết tài liệu')).toBeInTheDocument();
    expect(useToasts.getState().toasts.map((t) => t.description)).toEqual(['Disk full.']);
  });

  it('moves before the visible card it lands on', async () => {
    await renderBoard();
    await act(() => useBoard.getState().moveTask('k3', 'c1', ['k1', 'k3', 'k2']));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('k3', 'c1', { kind: 'before', value: 'k2' });
    expect(useBoard.getState().tasks.map((t) => t.id)).toEqual(['k1', 'k3', 'k2']);
  });
});

describe('data-changed', () => {
  it('reloads the board and keeps the focused field of the detail panel', async () => {
    render(<App />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));

    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    const title = within(panel).getByLabelText('Title');
    fireEvent.focus(title);
    fireEvent.change(title, { target: { value: 'Đang gõ dở' } });

    // The MCP server renamed the task and changed its source meanwhile.
    const fx = await import('@/test/fixtures');
    const remote = { ...fx.tasks[0], title: 'Renamed by Claude', source: 'MCP' };
    mockApi.boardListTasks.mockResolvedValue([remote, fx.tasks[1], fx.tasks[2]]);
    mockApi.boardGetTask.mockResolvedValue(remote);
    const calls = mockApi.boardListTasks.mock.calls.length;

    act(() => mocks.dataChangedHandler!());
    await waitFor(() => expect(mockApi.boardListTasks.mock.calls.length).toBe(calls + 1));
    expect(mockApi.boardListColumns).toHaveBeenCalledTimes(2);
    await waitFor(() => expect(within(panel).getByLabelText('Source')).toHaveValue('MCP'));
    expect(title).toHaveValue('Đang gõ dở');
    expect(screen.getByText('Renamed by Claude')).toBeInTheDocument();
  });
});

const panelOf = () => screen.getByRole('complementary', { name: 'Task details' });
const cardOf = (title: string) => screen.getByText(title).closest<HTMLElement>('[data-task-id]')!;
const order = (columnName: string) => Array.from(column(columnName).querySelectorAll('[data-task-id]')).map((el) => el.getAttribute('data-task-id'));

async function openTask(title: string) {
  fireEvent.click(cardOf(title));
  const panel = await screen.findByRole('complementary', { name: 'Task details' });
  await waitFor(() => expect(within(panel).getByLabelText('Title')).toHaveValue(title));
  return panel;
}

describe('detail panel: closing and switching', () => {
  it('a press outside closes it and saves the field being edited', async () => {
    await renderBoard();
    const panel = await openTask('Sửa lỗi tiếng Việt');
    const title = within(panel).getByLabelText('Title');
    act(() => title.focus());
    fireEvent.change(title, { target: { value: 'Sửa lỗi hiển thị' } });
    expect(mockApi.boardUpdateTask).not.toHaveBeenCalled();

    fireEvent.pointerDown(column('Done')); // the board, outside the panel
    await waitFor(() => expect(screen.queryByRole('complementary', { name: 'Task details' })).toBeNull());
    expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { title: 'Sửa lỗi hiển thị' });
  });

  it('presses inside the panel, in a dialog or in a toast keep it open; so does a right click', async () => {
    render(
      <>
        <BoardModule />
        <Toaster />
      </>,
    );
    await screen.findByText('Sửa lỗi tiếng Việt');
    const panel = await openTask('Sửa lỗi tiếng Việt');

    fireEvent.pointerDown(within(panel).getByLabelText('Source'));
    fireEvent.pointerDown(column('Done'), { button: 2 });
    act(() => void useToasts.getState().push({ title: 'Saved somewhere' }));
    fireEvent.pointerDown(await screen.findByRole('button', { name: 'Dismiss' }));
    expect(panelOf()).toBeInTheDocument();

    // The quick-create dialog (C) opens over the board: pressing in it doesn't close the panel behind.
    fireEvent.keyDown(document.body, { key: 'c' });
    const dialog = await screen.findByRole('dialog', { name: 'New task' });
    fireEvent.pointerDown(within(dialog).getByLabelText('Title'));
    expect(panelOf()).toBeInTheDocument();
  });

  it('pressing a card (the start of a drag) neither closes nor switches; clicking it switches with a slide', async () => {
    await renderBoard();
    const panel = await openTask('Sửa lỗi tiếng Việt');
    const title = within(panel).getByLabelText('Title');
    act(() => title.focus());
    fireEvent.change(title, { target: { value: 'Đổi tên' } });

    // Press + move on a card is a drag: no click follows. The panel stays on its task, but the edit saves.
    fireEvent.pointerDown(cardOf('Kéo thả thẻ'));
    expect(within(panelOf()).getByLabelText('Title')).toHaveValue('Đổi tên');
    expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { title: 'Đổi tên' });

    // A click switches: the old sheet slides out first, then the new one opens.
    fireEvent.click(cardOf('Kéo thả thẻ'));
    expect(panelOf()).toHaveAttribute('data-leaving');
    expect(panelOf()).toHaveClass('slide-out-right');
    await waitFor(() => expect(within(panelOf()).getByLabelText('Title')).toHaveValue('Kéo thả thẻ'));
    expect(panelOf()).not.toHaveAttribute('data-leaving');
    expect(panelOf()).toHaveClass('slide-in-right');
    expect(useBoard.getState().selectedId).toBe('k3');
  });

  it('with reduced motion the switch is immediate', async () => {
    const spy = vi.spyOn(window, 'matchMedia').mockImplementation(
      (query: string) => ({ matches: query.includes('reduce'), media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
    );
    try {
      await renderBoard();
      await openTask('Sửa lỗi tiếng Việt');
      fireEvent.click(cardOf('Kéo thả thẻ'));
      expect(panelOf()).not.toHaveAttribute('data-leaving');
      expect(within(panelOf()).getByLabelText('Title')).toHaveValue('Kéo thả thẻ');
    } finally {
      spy.mockRestore();
    }
  });

  it('clicking the card that is already open does nothing special', async () => {
    await renderBoard();
    const panel = await openTask('Sửa lỗi tiếng Việt');
    fireEvent.pointerDown(cardOf('Sửa lỗi tiếng Việt'));
    fireEvent.click(cardOf('Sửa lỗi tiếng Việt'));
    expect(panelOf()).toBe(panel);
    expect(panel).not.toHaveAttribute('data-leaving');
    expect(useBoard.getState().selectedId).toBe('k1');
  });
});

describe('start and due dates', () => {
  it('save on blur with only the changed field; empty clears', async () => {
    await renderBoard();
    const panel = await openTask('Sửa lỗi tiếng Việt');
    const due = within(panel).getByLabelText('Due date');
    expect(within(panel).getByLabelText('Start date')).toHaveValue('');

    act(() => due.focus());
    fireEvent.change(due, { target: { value: '2026-12-12' } });
    act(() => due.blur());
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { dueDate: '2026-12-12' }));
    // The card shows it now.
    await waitFor(() => expect(within(cardOf('Sửa lỗi tiếng Việt')).getByText(formatDay('2026-12-12'))).toBeInTheDocument());

    mockApi.boardUpdateTask.mockClear();
    act(() => due.focus());
    act(() => due.blur()); // unchanged → nothing sent
    expect(mockApi.boardUpdateTask).not.toHaveBeenCalled();

    act(() => due.focus());
    fireEvent.change(due, { target: { value: '' } });
    act(() => due.blur());
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { dueDate: '' }));
  });

  it('shows the core error and goes back to the saved date', async () => {
    await renderBoard();
    const panel = await openTask('Sửa lỗi tiếng Việt');
    const message = 'The start date (2026-12-20) is after the due date (2026-12-12). Pick a start date on or before the due date, or a later due date.';
    mockApi.boardUpdateTask.mockRejectedValueOnce({ code: 'invalid', message });
    const start = within(panel).getByLabelText('Start date');
    act(() => start.focus());
    fireEvent.change(start, { target: { value: '2026-12-20' } });
    act(() => start.blur());
    await waitFor(() => expect(useToasts.getState().toasts.map((t) => t.description)).toEqual([message]));
    expect(useToasts.getState().toasts[0].title).toBe('Could not save');
    await waitFor(() => expect(start).toHaveValue(''));
    expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { startDate: '2026-12-20' });
  });

  it('a card shows its due date (calendar icon + short date), not its start date', async () => {
    const fx = await import('@/test/fixtures');
    mockApi.boardListTasks.mockResolvedValue([
      { ...fx.tasks[0], startDate: '2026-12-01', dueDate: '2026-12-12' },
      fx.tasks[1],
      fx.tasks[2],
    ]);
    await renderBoard();
    const card = cardOf('Sửa lỗi tiếng Việt');
    const due = within(card).getByText(formatDay('2026-12-12'));
    expect(due.tagName).toBe('TIME');
    expect(due).toHaveAttribute('dateTime', '2026-12-12');
    expect(due.parentElement).toHaveAttribute('title', `Due ${formatDayLong('2026-12-12')}`);
    expect(due.parentElement?.querySelector('svg')).not.toBeNull();
    expect(within(card).queryByText(formatDay('2026-12-01'))).toBeNull();
    expect(cardOf('Viết tài liệu').querySelector('time')).toBeNull();
  });
});

describe('sort', () => {
  async function seed() {
    const fx = await import('@/test/fixtures');
    const t = (id: string, title: string, over: Partial<(typeof fx.tasks)[number]> = {}) => ({ ...fx.tasks[1], id, title, ...over });
    mockApi.boardListTasks.mockImplementation(async (filter) =>
      [
        t('p1', 'Zebra', { sortKey: 'a', dueDate: null, createdAt: 3, updatedAt: 10 }),
        t('p2', 'ánh sáng', { sortKey: 'b', dueDate: '2026-12-20', createdAt: 1, updatedAt: 30 }),
        t('p3', 'Bình', { sortKey: 'c', dueDate: '2026-12-05', createdAt: 2, updatedAt: 20, typeId: 't1' }),
        t('p4', 'Mai', { sortKey: 'd', dueDate: null, createdAt: 4, updatedAt: 40 }),
      ].filter((x) => !filter.taskType || x.typeId === filter.taskType),
    );
  }

  it('orders the cards in each column; the choice is remembered on this computer', async () => {
    await seed();
    render(<BoardModule />);
    await screen.findByText('Zebra');
    const select = screen.getByRole('combobox', { name: 'Sort by' });
    expect(select).toHaveValue('due');
    const options = within(select).getAllByRole('option').map((o) => o.textContent);
    expect(options.slice(0, 6)).toEqual(['Due date', 'Title', 'Created', 'Updated', 'Priority', 'Manual']);
    // Then the custom fields that can be sorted by (no multi-select, no deleted field).
    expect(options.slice(6)).toEqual(['Priority', 'Estimate', 'Reviewed', 'Release', 'Spec', 'Customer']);
    // Due date: dated first (soonest first), then the rest newest-updated first.
    expect(order('Pending')).toEqual(['p3', 'p2', 'p4', 'p1']);

    fireEvent.change(select, { target: { value: 'title' } });
    expect(order('Pending')).toEqual(['p2', 'p3', 'p4', 'p1']);
    expect(localStorage.getItem('workdesk.board.sort')).toBe('title');

    fireEvent.change(select, { target: { value: 'created' } });
    expect(order('Pending')).toEqual(['p4', 'p1', 'p3', 'p2']);
    fireEvent.change(select, { target: { value: 'updated' } });
    expect(order('Pending')).toEqual(['p4', 'p2', 'p3', 'p1']);
    fireEvent.change(select, { target: { value: 'manual' } });
    expect(order('Pending')).toEqual(['p1', 'p2', 'p3', 'p4']);
    expect(localStorage.getItem('workdesk.board.sort')).toBe('manual');
  });

  it('filters keep working with a sort', async () => {
    await seed();
    render(<BoardModule />);
    await screen.findByText('Zebra');
    fireEvent.change(screen.getByRole('combobox', { name: 'Sort by' }), { target: { value: 'title' } });
    fireEvent.change(screen.getByRole('combobox', { name: 'Filter by type' }), { target: { value: 't1' } });
    await waitFor(() => expect(order('Pending')).toEqual(['p3']));
    expect(mockApi.boardListTasks).toHaveBeenLastCalledWith({ taskType: 't1' });
  });

  it('still works when storage throws', async () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('denied', 'SecurityError');
    });
    try {
      await seed();
      render(<BoardModule />);
      await screen.findByText('Zebra');
      fireEvent.change(screen.getByRole('combobox', { name: 'Sort by' }), { target: { value: 'title' } });
      expect(order('Pending')).toEqual(['p2', 'p3', 'p4', 'p1']);
    } finally {
      vi.restoreAllMocks();
    }
  });

  it('a profile switch keeps the sort (a preference of this computer)', async () => {
    await renderBoard();
    act(() => useBoard.getState().setSort('updated'));
    await act(() => useBoard.getState().resetForProfile());
    expect(useBoard.getState().sort).toBe('updated');
  });
});

describe('drag and drop with a sort', () => {
  it('sorted: a drop in its own column changes nothing (no backend call)', async () => {
    await renderBoard();
    useBoard.setState({ sort: 'title' });
    const before = useBoard.getState().tasks;
    await act(() => useBoard.getState().moveTask('k2', 'c1', ['k2', 'k1']));
    expect(mockApi.boardMoveTask).not.toHaveBeenCalled();
    expect(useBoard.getState().tasks).toBe(before);
  });

  it('sorted: a drop in another column moves it there, on top (the sort decides where it shows)', async () => {
    await renderBoard();
    useBoard.setState({ sort: 'due' });
    const fx = await import('@/test/fixtures');
    mockApi.boardMoveTask.mockResolvedValueOnce({ ...fx.tasks[2], columnId: 'c1', columnName: 'Pending', sortKey: '0' });
    await act(() => useBoard.getState().moveTask('k3', 'c1', ['k1', 'k3', 'k2']));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('k3', 'c1', { kind: 'top' });
    expect(useBoard.getState().tasks.find((t) => t.id === 'k3')?.columnId).toBe('c1');
  });

  it('manual: drops land where they were dropped, in the same column too', async () => {
    await renderBoard();
    useBoard.setState({ sort: 'manual' });
    await act(() => useBoard.getState().moveTask('k2', 'c1', ['k2', 'k1']));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('k2', 'c1', { kind: 'before', value: 'k1' });
    expect(useBoard.getState().tasks.map((t) => t.id)).toEqual(['k2', 'k1', 'k3']);
  });
});
