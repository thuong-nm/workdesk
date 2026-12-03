import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { TrashedField, TrashedTask } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const mocks = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { useTrash, matchesQuery, fold } = await import('./store');
const { useApp } = await import('@/stores/app');
const { useAccount } = await import('@/stores/account');
const { useProjects } = await import('@/stores/projects');
const { useToasts } = await import('@/stores/toasts');
const { useBoard } = await import('@/modules/board/store');
const { useNotes } = await import('@/modules/notes/store');
const { App } = await import('@/App');

const now = Date.now();
const personal = { id: 'w-me', name: 'Personal', personal: true, role: 'owner' as const };
const web = { id: 'w-web', name: 'Website relaunch', personal: false, role: 'owner' as const };
const trashed = (id: string, title: string, board: TrashedTask['board'], ago: number, description = ''): TrashedTask => ({
  task: { ...fx.tasks[1], id, title, description, deleted: true },
  board,
  trashedAt: now - ago,
});
const docs = trashed('k2', 'Viết tài liệu', personal, 1_000, 'Hỏi **Đặng Thuỳ Trâm** về mục lục.');
const banner = trashed('k9', 'Banner khuyến mãi cũ', web, 5_000);
const BOARD_TRASH = [docs, banner];

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useTrash.getState().reset();
  useApp.setState(useApp.getInitialState(), true);
  useAccount.setState(useAccount.getInitialState(), true);
  useProjects.setState(useProjects.getInitialState(), true);
  useBoard.setState(useBoard.getInitialState(), true);
  useNotes.getState().resetForProfile();
  useToasts.setState({ toasts: [] });
  mockApi.boardListTrashAll.mockResolvedValue(BOARD_TRASH);
  mockApi.notesListTrash.mockResolvedValue([fx.trashedNote]);
});

const list = () => screen.getByRole('list', { name: 'Items in the trash' });
const titles = () => within(list()).getAllByRole('listitem').map((li) => li.querySelector('.wd-text-card-title')!.textContent);
const chip = (name: RegExp) => within(screen.getByRole('group', { name: 'Show in the trash' })).getByRole('button', { name });
const toastTitles = () => useToasts.getState().toasts.map((t) => t.title);

async function openTrash() {
  render(<App />);
  fireEvent.click(within(screen.getByRole('navigation', { name: 'Modules' })).getByRole('button', { name: 'Trash' }));
  await screen.findByRole('list', { name: 'Items in the trash' });
}

describe('trash view', () => {
  it('merges every kind, newest first, with where each was and a chip per kind', async () => {
    await openTrash();
    expect(titles()).toEqual(['Viết tài liệu', 'Banner khuyến mãi cũ', 'Old draft']);
    const rows = within(list()).getAllByRole('listitem');
    expect(rows[0]).toHaveTextContent('My board · deleted just now');
    expect(rows[1]).toHaveTextContent('Website relaunch');
    expect(rows[2]).toHaveTextContent('Notes · deleted 1 hour ago');
    // A line of its text, without the Markdown.
    expect(rows[0]).toHaveTextContent('Hỏi Đặng Thuỳ Trâm về mục lục.');

    expect(chip(/^All/)).toHaveAccessibleName('All, 3');
    expect(chip(/^All/)).toHaveAttribute('aria-pressed', 'true');
    expect(chip(/^Board/)).toHaveAccessibleName('Board, 2');
    expect(chip(/^Notes/)).toHaveAccessibleName('Notes, 1');
    fireEvent.click(chip(/^Notes/));
    expect(titles()).toEqual(['Old draft']);
    fireEvent.click(chip(/^Board/));
    expect(titles()).toEqual(['Viết tài liệu', 'Banner khuyến mãi cũ']);
  });

  it('searches titles and text, ignoring case and Vietnamese accents', async () => {
    await openTrash();
    const search = screen.getByRole('searchbox', { name: 'Search the trash' });
    fireEvent.change(search, { target: { value: 'viet TAI' } });
    expect(titles()).toEqual(['Viết tài liệu']);
    fireEvent.change(search, { target: { value: 'dang thuy' } });
    expect(titles()).toEqual(['Viết tài liệu']);
    fireEvent.change(search, { target: { value: 'khuyen mai' } });
    expect(titles()).toEqual(['Banner khuyến mãi cũ']);
    fireEvent.change(search, { target: { value: 'zzz' } });
    expect(screen.getByText('Nothing in the trash matches.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Clear search' }));
    expect(titles()).toHaveLength(3);

    expect(fold('Đặng Thuỳ')).toBe('dang thuy');
    expect(matchesQuery({ id: 'x', source: 'notes', title: 'Hồ sơ', body: 'Đà Lạt', origin: '', trashedAt: 0 }, 'ho da lat')).toBe(true);
  });

  it('opens a row to a read-only preview', async () => {
    await openTrash();
    const open = within(list()).getByRole('button', { name: /^Old draft/ });
    expect(open).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(open);
    expect(open).toHaveAttribute('aria-expanded', 'true');
    const preview = document.getElementById(open.getAttribute('aria-controls')!)!;
    expect(within(preview).getByText('old').tagName).toBe('EM');
    expect(within(preview).queryByRole('textbox')).toBeNull();
  });

  it('restores through the item’s own source, on its own board', async () => {
    await openTrash();
    fireEvent.click(screen.getByRole('button', { name: 'Restore Banner khuyến mãi cũ' }));
    await waitFor(() => expect(mockApi.boardRestoreTask).toHaveBeenCalledWith('k9', 'w-web'));
    await waitFor(() => expect(titles()).toEqual(['Viết tài liệu', 'Old draft']));
    expect(toastTitles()).toContain('“Banner khuyến mãi cũ” is back');

    fireEvent.click(screen.getByRole('button', { name: 'Restore Old draft' }));
    await waitFor(() => expect(mockApi.notesRestore).toHaveBeenCalledWith('n9'));
    await waitFor(() => expect(titles()).toEqual(['Viết tài liệu']));
  });

  it('deletes forever after asking, and warns when the task is in a shared project', async () => {
    await openTrash();
    fireEvent.click(screen.getByRole('button', { name: 'Delete Viết tài liệu forever' }));
    let dialog = await screen.findByRole('dialog', { name: 'Delete “Viết tài liệu” forever?' });
    expect(dialog).not.toHaveTextContent('shared project');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(mockApi.boardPurgeTask).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Delete Banner khuyến mãi cũ forever' }));
    dialog = await screen.findByRole('dialog', { name: 'Delete “Banner khuyến mãi cũ” forever?' });
    expect(dialog).toHaveTextContent('It is in the shared project “Website relaunch”, so it is deleted for every member.');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete forever' }));
    await waitFor(() => expect(mockApi.boardPurgeTask).toHaveBeenCalledWith('k9', 'w-web'));
    await waitFor(() => expect(titles()).toEqual(['Viết tài liệu', 'Old draft']));
  });

  it('"Empty trash" deletes exactly what the filter shows, saying how many and that some are shared', async () => {
    const other = trashed('k8', 'Cũ nữa', personal, 9_000);
    mockApi.boardListTrashAll.mockResolvedValue([docs, banner, other]);
    mockApi.boardEmptyTrash.mockResolvedValue(1);
    await openTrash();
    fireEvent.click(chip(/^Board/));
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search the trash' }), { target: { value: 'viet' } });
    expect(titles()).toEqual(['Viết tài liệu']);

    fireEvent.click(screen.getByRole('button', { name: 'Empty trash' }));
    let dialog = await screen.findByRole('dialog', { name: 'Delete 1 item forever?' });
    expect(dialog).toHaveTextContent('Only what the filter shows is deleted');
    expect(dialog).not.toHaveTextContent('shared projects');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete 1 item' }));
    // Only part of the personal board's trash: that task alone.
    await waitFor(() => expect(mockApi.boardPurgeTask).toHaveBeenCalledWith('k2', 'w-me'));
    expect(mockApi.boardEmptyTrash).not.toHaveBeenCalled();
    expect(mockApi.notesPurge).not.toHaveBeenCalled();
    await waitFor(() => expect(toastTitles()).toContain('1 item deleted for good'));

    // Every board task now: whole boards are emptied in one call each, the notes stay.
    mockApi.boardListTrashAll.mockResolvedValue([banner, other]);
    act(() => useTrash.getState().setSearch(''));
    await act(() => useTrash.getState().load());
    fireEvent.click(screen.getByRole('button', { name: 'Empty trash' }));
    dialog = await screen.findByRole('dialog', { name: 'Delete 2 items forever?' });
    expect(dialog).toHaveTextContent('Some of them are in shared projects: they are deleted for every member.');
    mockApi.boardListTrashAll.mockResolvedValueOnce([banner, other]).mockResolvedValue([]);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete 2 items' }));
    await waitFor(() => expect(mockApi.boardEmptyTrash).toHaveBeenCalledTimes(2));
    expect(mockApi.boardEmptyTrash.mock.calls.map((c) => c[0]).sort()).toEqual(['w-me', 'w-web']);
    expect(mockApi.notesEmptyTrash).not.toHaveBeenCalled();
    await waitFor(() => expect(toastTitles()).toContain('2 items deleted for good'));
  });

  it('shows the kinds it could read when one fails, and reloads on data-changed', async () => {
    mockApi.notesListTrash.mockRejectedValue({ code: 'storage', message: 'Disk unreadable.' });
    await openTrash();
    expect(titles()).toEqual(['Viết tài liệu', 'Banner khuyến mãi cũ']);
    expect(screen.getByRole('alert')).toHaveTextContent('Notes could not be read: Disk unreadable.');

    mockApi.notesListTrash.mockResolvedValue([fx.trashedNote]);
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));
    act(() => mocks.dataChangedHandler!());
    await waitFor(() => expect(titles()).toEqual(['Viết tài liệu', 'Banner khuyến mãi cũ', 'Old draft']));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('lists the deleted custom fields of every board under their own chip; restores and purges them on their board', async () => {
    const field = (id: string, name: string, board: TrashedField['board'], ago: number, options: string[] = []): TrashedField => ({
      field: {
        ...fx.fields[0],
        id,
        name,
        kind: options.length ? 'select' : 'number',
        options: options.map((o, i) => ({ id: `o${i}`, name: o, color: 'blue' })),
        deleted: true,
      },
      board,
      trashedAt: now - ago,
    });
    mockApi.boardListFieldTrashAll.mockResolvedValue([field('f-mood', 'Mood', personal, 3_000, ['Happy', 'Tired']), field('f-pts', 'Points', web, 7_000)]);
    await openTrash();
    expect(titles()).toEqual(['Viết tài liệu', 'Mood', 'Banner khuyến mãi cũ', 'Points', 'Old draft']);
    expect(chip(/^Fields/)).toHaveAccessibleName('Fields, 2');
    fireEvent.click(chip(/^Fields/));
    expect(titles()).toEqual(['Mood', 'Points']);
    const rows = within(list()).getAllByRole('listitem');
    expect(rows[0]).toHaveTextContent('Select field. Options: Happy, Tired.');
    expect(rows[1]).toHaveTextContent('Website relaunch');

    fireEvent.click(screen.getByRole('button', { name: 'Restore Mood' }));
    await waitFor(() => expect(mockApi.boardRestoreField).toHaveBeenCalledWith('f-mood', 'w-me'));
    await waitFor(() => expect(titles()).toEqual(['Points']));

    fireEvent.click(screen.getByRole('button', { name: 'Delete Points forever' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete “Points” forever?' });
    expect(dialog).toHaveTextContent('shared project “Website relaunch”');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete forever' }));
    await waitFor(() => expect(mockApi.boardPurgeField).toHaveBeenCalledWith('f-pts', 'w-web'));
    await waitFor(() => expect(screen.queryByText('Points')).toBeNull());
  });

  it('says so when the trash is empty', async () => {
    mockApi.boardListTrashAll.mockResolvedValue([]);
    mockApi.notesListTrash.mockResolvedValue([]);
    render(<App />);
    fireEvent.click(within(screen.getByRole('navigation', { name: 'Modules' })).getByRole('button', { name: 'Trash' }));
    expect(await screen.findByText('The trash is empty. Nice and tidy.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Empty trash' })).toBeDisabled();
  });
});
