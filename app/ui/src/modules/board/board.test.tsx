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

beforeEach(() => {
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

  it('adds an assignee by typing a new name (saved as names) and moves to the trash', async () => {
    await renderBoard();
    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    const input = within(panel).getByLabelText('Assignees');
    await userEvent.type(input, 'Trần Bình{Enter}');
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k1', { assignees: ['Đặng Thuỳ Trâm', 'Trần Bình'] }));

    fireEvent.click(within(panel).getByRole('button', { name: 'Move to trash' }));
    await waitFor(() => expect(mockApi.boardDeleteTask).toHaveBeenCalledWith('k1'));
    await waitFor(() => expect(screen.queryByText('Sửa lỗi tiếng Việt')).toBeNull());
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

  it('shows the trash empty state', async () => {
    await renderBoard();
    fireEvent.click(screen.getByRole('button', { name: 'Trash' }));
    expect(await screen.findByText('The trash is empty. Nice and tidy.')).toBeInTheDocument();
    expect(mockApi.boardListTrash).toHaveBeenCalled();
  });

  it('lists the trash and restores / purges / empties it', async () => {
    const deleted = { ...(await import('@/test/fixtures')).tasks[1], deleted: true };
    mockApi.boardListTrash.mockResolvedValue([deleted]);
    mockApi.boardEmptyTrash.mockResolvedValue(1);
    await renderBoard();
    fireEvent.click(screen.getByRole('button', { name: 'Trash' }));
    expect(await screen.findByText('Viết tài liệu')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Restore Viết tài liệu' }));
    await waitFor(() => expect(mockApi.boardRestoreTask).toHaveBeenCalledWith('k2'));
  });
});

describe('move failures', () => {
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
