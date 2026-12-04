import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useBoard } = await import('./store');
const { useToasts } = await import('@/stores/toasts');
const { BoardModule } = await import('./BoardModule');
const { Toaster } = await import('@/components/ui/Toaster');
const { formatMoment, toLocalInput } = await import('@/lib/dates');
const fx = await import('@/test/fixtures');

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useBoard.setState(useBoard.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});
afterEach(() => vi.useRealTimers());

async function openTask(title: string) {
  render(
    <>
      <BoardModule />
      <Toaster />
    </>,
  );
  fireEvent.click(await screen.findByText(title));
  const panel = await screen.findByRole('complementary', { name: 'Task details' });
  return within(panel).getByRole('region', { name: 'Updates' });
}

const entries = (section: HTMLElement) =>
  within(section)
    .queryAllByRole('listitem')
    .map((li) => li.textContent);

describe('task updates', () => {
  it('lists the updates newest first with time, author and text (line breaks kept)', async () => {
    const section = await openTask('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(entries(section)).toHaveLength(2));
    expect(mockApi.boardListTaskUpdates).toHaveBeenCalledWith('k1');
    const [first, second] = within(section).getAllByRole('listitem');
    expect(first).toHaveTextContent(formatMoment(fx.taskUpdates[0].at));
    expect(first).toHaveTextContent('Đặng Thuỳ Trâm');
    expect(within(first).getByText(/Gửi bản sửa cho An\./).textContent).toBe('Gửi bản sửa cho An.\nCòn thiếu test.');
    expect(second).toHaveTextContent(formatMoment(fx.taskUpdates[1].at));
    expect(second).not.toHaveTextContent('·'); // no author
  });

  it('shows one muted line when there are none', async () => {
    const section = await openTask('Viết tài liệu');
    expect(await within(section).findByText('No updates yet')).toBeInTheDocument();
  });

  it('adds an update at "now" by default (the field shows the current time)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(2026, 11, 3, 9, 41));
    const section = await openTask('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(entries(section)).toHaveLength(2));
    expect(within(section).getByLabelText('When')).toHaveValue('2026-12-03T09:41');
    const add = within(section).getByRole('button', { name: 'Add update' });
    expect(add).toBeDisabled();

    await userEvent.type(within(section).getByLabelText('What happened?'), 'Gọi cho khách');
    fireEvent.click(add);
    await waitFor(() => expect(mockApi.boardAddTaskUpdate).toHaveBeenCalledWith('k1', 'Gọi cho khách', undefined));
    await waitFor(() => expect(entries(section)).toHaveLength(3));
    expect(entries(section)[0]).toContain('Gọi cho khách');
    expect(within(section).getByLabelText('What happened?')).toHaveValue('');
  });

  it('adds at a chosen time with Ctrl+Enter, and keeps newest-first order', async () => {
    const section = await openTask('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(entries(section)).toHaveLength(2));
    const at = new Date(2026, 10, 30, 8, 0).getTime(); // between the two fixtures
    fireEvent.change(within(section).getByLabelText('When'), { target: { value: toLocalInput(at) } });
    const text = within(section).getByLabelText('What happened?');
    fireEvent.change(text, { target: { value: 'Họp nhanh' } });
    fireEvent.keyDown(text, { key: 'Enter', ctrlKey: true });
    await waitFor(() => expect(mockApi.boardAddTaskUpdate).toHaveBeenCalledWith('k1', 'Họp nhanh', at));
    await waitFor(() => expect(entries(section)).toHaveLength(3));
    expect(entries(section)[1]).toContain('Họp nhanh');
    // A plain Enter is a new line, not "add".
    fireEvent.change(text, { target: { value: 'line one' } });
    fireEvent.keyDown(text, { key: 'Enter' });
    expect(mockApi.boardAddTaskUpdate).toHaveBeenCalledTimes(1);
  });

  it('shows the validation error from the core and keeps the text', async () => {
    const message = 'An update can hold up to 10 000 characters (this one has 10 001). Shorten it or split it in two.';
    mockApi.boardAddTaskUpdate.mockRejectedValueOnce({ code: 'invalid', message });
    const section = await openTask('Sửa lỗi tiếng Việt');
    const text = within(section).getByLabelText('What happened?');
    fireEvent.change(text, { target: { value: 'quá dài' } });
    fireEvent.keyDown(text, { key: 'Enter', metaKey: true });
    expect(await screen.findByRole('alert')).toHaveTextContent(message);
    expect(screen.getByRole('alert')).toHaveTextContent('Could not add the update');
    expect(text).toHaveValue('quá dài');
  });

  it('edits in place: Enter saves only what changed, Escape cancels without closing the panel', async () => {
    const section = await openTask('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(entries(section)).toHaveLength(2));
    fireEvent.click(within(section).getByText('Tái hiện được lỗi.'));
    const text = within(section).getByLabelText('What happened?', { selector: 'li textarea' });
    expect(text).toHaveFocus();
    expect(within(section).getByLabelText('When', { selector: 'li input' })).toHaveValue(toLocalInput(fx.taskUpdates[1].at));

    // Escape: back to the entry, nothing saved, the panel stays.
    fireEvent.change(text, { target: { value: 'nháp' } });
    fireEvent.keyDown(text, { key: 'Escape' });
    expect(within(section).getByText('Tái hiện được lỗi.')).toBeInTheDocument();
    expect(mockApi.boardUpdateTaskUpdate).not.toHaveBeenCalled();
    expect(screen.getByRole('complementary', { name: 'Task details' })).toBeInTheDocument();

    fireEvent.click(within(section).getByText('Tái hiện được lỗi.'));
    const again = within(section).getByLabelText('What happened?', { selector: 'li textarea' });
    fireEvent.change(again, { target: { value: 'Tái hiện được lỗi trên Windows.' } });
    fireEvent.keyDown(again, { key: 'Enter' });
    await waitFor(() => expect(mockApi.boardUpdateTaskUpdate).toHaveBeenCalledWith('u1', { text: 'Tái hiện được lỗi trên Windows.' }));
    expect(await within(section).findByText('Tái hiện được lỗi trên Windows.')).toBeInTheDocument();
  });

  it('leaving the edited entry saves it (a new time too)', async () => {
    const section = await openTask('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(entries(section)).toHaveLength(2));
    fireEvent.click(within(section).getByText('Tái hiện được lỗi.'));
    const when = within(section).getByLabelText('When', { selector: 'li input' });
    const at = new Date(2026, 11, 3, 7, 5).getTime();
    fireEvent.change(when, { target: { value: toLocalInput(at) } });
    act(() => (document.activeElement as HTMLElement).blur());
    await waitFor(() => expect(mockApi.boardUpdateTaskUpdate).toHaveBeenCalledWith('u1', { at }));
    // Now the newest: first in the list.
    await waitFor(() => expect(entries(section)[0]).toContain('Tái hiện được lỗi.'));
  });

  it('deletes at once and Undo in the toast brings it back', async () => {
    const section = await openTask('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(entries(section)).toHaveLength(2));
    const [, second] = within(section).getAllByRole('listitem');
    fireEvent.click(within(second).getByRole('button', { name: 'Delete update' }));
    await waitFor(() => expect(entries(section)).toHaveLength(1));
    expect(mockApi.boardDeleteTaskUpdate).toHaveBeenCalledWith('u1');

    const toast = (await screen.findByText('Update deleted')).closest<HTMLElement>('[role="status"]')!;
    // Pressing the toast doesn't close the panel; Undo restores.
    const undo = within(toast).getByRole('button', { name: 'Undo' });
    fireEvent.pointerDown(undo);
    fireEvent.click(undo);
    await waitFor(() => expect(mockApi.boardRestoreTaskUpdate).toHaveBeenCalledWith('u1'));
    await waitFor(() => expect(entries(section)).toHaveLength(2));
    expect(screen.getByRole('complementary', { name: 'Task details' })).toBeInTheDocument();
  });

  it('keeps an unsent update when the panel closes and opens again', async () => {
    const section = await openTask('Sửa lỗi tiếng Việt');
    fireEvent.change(within(section).getByLabelText('What happened?'), { target: { value: 'chưa gửi' } });
    fireEvent.pointerDown(screen.getByRole('region', { name: 'Done' }));
    await waitFor(() => expect(screen.queryByRole('complementary', { name: 'Task details' })).toBeNull());
    fireEvent.click(screen.getByText('Sửa lỗi tiếng Việt'));
    const reopened = within(await screen.findByRole('complementary', { name: 'Task details' })).getByRole('region', { name: 'Updates' });
    expect(within(reopened).getByLabelText('What happened?')).toHaveValue('chưa gửi');
    expect(mockApi.boardAddTaskUpdate).not.toHaveBeenCalled();
  });
});

describe('status history', () => {
  const move = (id: string, from: string, to: string, at: number) => ({
    id,
    taskId: 'k1',
    at,
    text: `Moved from “${from}” to “${to}”.`,
    author: '',
    authorPerson: '',
    createdAt: at,
    updatedAt: at,
    kind: 'move' as const,
    fromColumn: from,
    toColumn: to,
  });
  const history = () => within(screen.getByRole('complementary', { name: 'Task details' })).getByRole('region', { name: 'Status history' });

  it('shows the column changes at the foot of the panel, apart from the updates, newest first and read-only', async () => {
    const older = move('m1', 'Inprocess', 'Done', Date.UTC(2026, 10, 20, 8, 0));
    const newer = move('m2', 'Done', 'Pending', Date.UTC(2026, 11, 3, 7, 5));
    mockApi.boardListTaskUpdates.mockResolvedValue([newer, ...structuredClone(fx.taskUpdates), older]);
    const section = await openTask('Sửa lỗi tiếng Việt');
    await waitFor(() => expect(entries(section)).toHaveLength(2));
    expect(within(section).queryByText(/Moved from/)).toBeNull();

    const rows = within(history()).getAllByRole('listitem');
    expect(rows.map((r) => r.querySelector('[aria-hidden]')!.textContent)).toEqual(['Done → Pending', 'Inprocess → Done']);
    expect(rows[0]).toHaveTextContent('From Done to Pending');
    expect(rows[0]).toHaveTextContent(formatMoment(newer.at));
    expect(within(history()).queryByRole('button')).toBeNull();
  });

  it('says so when the task never changed column', async () => {
    await openTask('Viết tài liệu');
    expect(await within(history()).findByText('Not moved to another column yet.')).toBeInTheDocument();
  });

  it('a move of the open task to another column shows up at once', async () => {
    await openTask('Sửa lỗi tiếng Việt');
    await within(history()).findByText('Not moved to another column yet.');
    mockApi.boardListTaskUpdates.mockResolvedValue([move('m3', 'Pending', 'Inprocess', Date.now()), ...structuredClone(fx.taskUpdates)]);
    await act(() => useBoard.getState().moveTaskToColumn('k1', 'c2'));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('k1', 'c2', { kind: 'top' });
    expect(await within(history()).findByText('From Pending to Inprocess')).toBeInTheDocument();
  });
});
