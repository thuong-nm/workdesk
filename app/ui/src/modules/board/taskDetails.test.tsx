import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useBoard } = await import('./store');
const { useProjects } = await import('@/stores/projects');
const { useAccount } = await import('@/stores/account');
const { useToasts } = await import('@/stores/toasts');
const { BoardModule } = await import('./BoardModule');
const { Toaster } = await import('@/components/ui/Toaster');
const fx = await import('@/test/fixtures');

/** A 1×1 PNG, as a member's picture. */
const PNG = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC';

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useBoard.setState(useBoard.getInitialState(), true);
  useProjects.setState(useProjects.getInitialState(), true);
  useAccount.setState(useAccount.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

async function renderBoard() {
  render(
    <>
      <BoardModule />
      <Toaster />
    </>,
  );
  await screen.findByText('Sửa lỗi tiếng Việt');
}

async function openTask(title: string) {
  fireEvent.click(screen.getByText(title));
  return screen.findByRole('complementary', { name: 'Task details' });
}

const card = (title: string) => screen.getByText(title).closest<HTMLElement>('[data-task-id]')!;

describe('task codes (D119)', () => {
  it('a card shows its code, and the panel copies it', async () => {
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await renderBoard();
    expect(within(card('Viết tài liệu')).getByText('#00002')).toBeInTheDocument();
    const panel = await openTask('Viết tài liệu');
    fireEvent.click(within(panel).getByRole('button', { name: 'Copy #00002' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('#00002'));
    await waitFor(() => expect(useToasts.getState().toasts.map((t) => t.title)).toContain('#00002 copied'));
  });
});

describe('the status (D136)', () => {
  it("is the task's column, and choosing another one moves the task", async () => {
    await renderBoard();
    const panel = await openTask('Sửa lỗi tiếng Việt');
    const status = within(panel).getByRole('combobox', { name: 'Status' });
    expect(within(status).getAllByRole('option').map((o) => o.textContent)).toEqual(['Pending', 'Inprocess', 'Done']);
    expect(status).toHaveValue('c1');
    mockApi.boardMoveTask.mockResolvedValue({ ...fx.tasks[0], columnId: 'c2', columnName: 'Inprocess' });
    fireEvent.change(status, { target: { value: 'c2' } });
    await waitFor(() => expect(mockApi.boardMoveTask).toHaveBeenCalledWith('k1', 'c2', { kind: 'top' }));
    await waitFor(() => expect(within(panel).getByRole('combobox', { name: 'Status' })).toHaveValue('c2'));
  });
});

describe('the description (D124)', () => {
  it('is edited like a note: saved a moment after typing, without leaving it', async () => {
    await renderBoard();
    const panel = await openTask('Viết tài liệu');
    fireEvent.click(within(panel).getByRole('button', { name: 'Edit description' }));
    const box = within(panel).getByRole('textbox', { name: 'Description' });
    await userEvent.type(box, 'Hi');
    expect(box).toHaveFocus();
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k2', { description: 'Hi' }), { timeout: 2000 });
    expect(within(panel).getByText('Markdown. Saved as you type.')).toBeInTheDocument();
  });
});

describe('the source detail (D120)', () => {
  it('is added from a button under the description, in a dialog', async () => {
    await renderBoard();
    const panel = await openTask('Viết tài liệu');
    fireEvent.click(within(panel).getByRole('button', { name: 'Add source detail' }));
    const dialog = await screen.findByRole('dialog', { name: 'Source detail' });
    expect(within(dialog).getByText('Họp tuần')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Edit source detail' }));
    const box = within(dialog).getByRole('textbox', { name: 'Source detail' });
    await userEvent.type(box, '## Ticket');
    fireEvent.blur(box);
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k2', { sourceDetail: '## Ticket' }));
  });

  it('is shown rendered when the task has one', async () => {
    mockApi.boardListTasks.mockResolvedValue(fx.tasks.map((t) => (t.id === 'k1' ? { ...t, sourceDetail: '## Steps\n1. Open it' } : t)));
    await renderBoard();
    const panel = await openTask('Sửa lỗi tiếng Việt');
    fireEvent.click(within(panel).getByRole('button', { name: 'Show source detail' }));
    const dialog = await screen.findByRole('dialog', { name: 'Source detail' });
    expect(within(dialog).getByRole('heading', { name: 'Steps' })).toBeInTheDocument();
  });
});

describe('people (D121–D123)', () => {
  it("cards and the panel show assignees' pictures, and who created a task", async () => {
    mockApi.boardListPeople.mockResolvedValue([{ ...fx.people[0], avatar: PNG }, fx.people[1]]);
    mockApi.boardListTasks.mockResolvedValue(fx.tasks.map((t) => (t.id === 'k1' ? { ...t, createdBy: 'Đặng Thuỳ Trâm', createdByPerson: 'p1' } : t)));
    await renderBoard();
    expect(card('Sửa lỗi tiếng Việt').querySelector('img')?.getAttribute('src')).toBe(PNG);
    expect(card('Kéo thả thẻ').querySelectorAll('img')).toHaveLength(1);
    const panel = await openTask('Sửa lỗi tiếng Việt');
    expect(within(panel).getByText('by Đặng Thuỳ Trâm')).toBeInTheDocument();
  });

  it('a project assigns tasks to its members only', async () => {
    useAccount.setState({ status: fx.signedIn });
    mockApi.projectsList.mockResolvedValue(fx.accountBoards('w-web'));
    mockApi.boardListTasks.mockResolvedValue(fx.tasks.map((t) => ({ ...t, projectId: 'w-web', assignees: [] })));
    mockApi.boardListPeople.mockResolvedValue([
      { id: 'person-u1', name: 'Đặng Thuỳ Trâm', member: true, avatar: PNG },
      { id: 'person-u2', name: 'Nguyễn Văn An', member: true },
      { id: 'p-old', name: 'Someone typed' },
    ]);
    await renderBoard();
    await waitFor(() => expect(useProjects.getState().status).toBe('ready'));
    const panel = await openTask('Viết tài liệu');
    const pick = within(panel).getByLabelText('Assignees');
    expect(within(pick).getAllByRole('option').map((o) => o.textContent)).toEqual(['Add a member…', 'Đặng Thuỳ Trâm', 'Nguyễn Văn An']);
    fireEvent.change(pick, { target: { value: 'person-u2' } });
    await waitFor(() => expect(mockApi.boardUpdateTask).toHaveBeenCalledWith('k2', { assignees: ['person-u2'] }));
  });

  it('the status history says who moved the task', async () => {
    mockApi.boardListTaskUpdates.mockResolvedValue([
      { ...fx.taskUpdates[1], id: 'm1', kind: 'move', fromColumn: 'Pending', toColumn: 'Done', author: 'Claude', authorPerson: '' },
    ]);
    await renderBoard();
    const panel = await openTask('Sửa lỗi tiếng Việt');
    const history = await within(panel).findByRole('region', { name: 'Status history' });
    await waitFor(() => expect(within(history).getByText('by Claude')).toBeInTheDocument());
  });
});
