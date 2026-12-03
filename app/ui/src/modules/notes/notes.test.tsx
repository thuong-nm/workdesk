import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { Note } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const mocks = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { useNotes, SAVE_DEBOUNCE_MS } = await import('./store');
const { useApp } = await import('@/stores/app');
const { useToasts } = await import('@/stores/toasts');
const { useBoard } = await import('@/modules/board/store');
const { NotesModule } = await import('./NotesModule');
const { App } = await import('@/App');

beforeEach(() => {
  resetMockApi();
  // Also drops pending saves and timers left by the previous test.
  useNotes.getState().resetForProfile();
  useApp.setState(useApp.getInitialState(), true);
  useBoard.setState(useBoard.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const list = () => screen.getByRole('list', { name: 'Notes' });
const rows = () => within(list()).getAllByRole('button');
const row = (name: RegExp) => within(list()).getByRole('button', { name });
const titleField = () => screen.getByRole('textbox', { name: 'Title' });
const toastTitles = () => useToasts.getState().toasts.map((t) => t.title);
const note = (over: Partial<Note>): Note => ({ ...fx.notes[1], ...over });

async function renderNotes() {
  const utils = render(<NotesModule />);
  await screen.findByRole('list', { name: 'Notes' });
  return utils;
}

/** The whole app, on the Notes module. */
async function renderAppOnNotes() {
  render(<App />);
  fireEvent.click(within(screen.getByRole('navigation', { name: 'Modules' })).getByRole('button', { name: 'Notes' }));
  await screen.findByRole('list', { name: 'Notes' });
}

async function openAndType(rowName: RegExp, text: string) {
  fireEvent.click(row(rowName));
  fireEvent.click(screen.getByRole('button', { name: 'Edit note' }));
  const area = screen.getByRole('textbox', { name: 'Note' });
  fireEvent.change(area, { target: { value: text } });
  return area;
}

describe('notes list', () => {
  it('shows pinned notes first with a pin, a plain-text snippet and the edited time', async () => {
    await renderNotes();
    expect(rows().map((r) => r.getAttribute('aria-label'))).toEqual([
      expect.stringMatching(/^Họp tuần, pinned, edited /),
      'Release checklist, edited 5 min ago',
      expect.stringMatching(/^Ý tưởng, edited /),
    ]);
    const pinned = row(/^Họp tuần/);
    // The heading that repeats the title is skipped; Markdown is gone.
    expect(within(pinned).getByText('Việc cần làm Chốt bản phát hành 0.2 Gửi biên bản')).toBeInTheDocument();
    expect(pinned.querySelector('svg')).not.toBeNull();
    expect(row(/^Release checklist/).querySelector('svg')).toBeNull();
    expect(within(row(/^Release checklist/)).getByText('5 min ago')).toBeInTheDocument();
    expect(screen.getByText('3 notes')).toBeInTheDocument();
    // Nothing is open yet.
    expect(screen.getByText('Pick a note, or start a new one.')).toBeInTheDocument();
  });

  it('calls a note without a title "Untitled"', async () => {
    mockApi.notesList.mockResolvedValue([note({ id: 'x', title: '', body: 'Chỉ có nội dung' })]);
    await renderNotes();
    expect(row(/^Untitled, edited/)).toBeInTheDocument();
  });

  it('opens a note: the title field, the rendered body and the meta line', async () => {
    await renderNotes();
    fireEvent.click(row(/^Họp tuần/));
    expect(row(/^Họp tuần/)).toHaveAttribute('aria-current', 'true');
    expect(titleField()).toHaveValue('Họp tuần');
    expect(screen.getByRole('heading', { name: 'Việc cần làm' })).toBeInTheDocument();
    expect(screen.getByText(/Edited .* · Pinned/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Unpin' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Export .md' })).toBeEnabled();
  });

  it('moves the selection with the arrow keys, Home and End', async () => {
    await renderNotes();
    const first = row(/^Họp tuần/);
    expect(first).toHaveAttribute('tabindex', '0');
    expect(row(/^Release checklist/)).toHaveAttribute('tabindex', '-1');
    act(() => first.focus());
    fireEvent.keyDown(first, { key: 'ArrowDown' });
    expect(row(/^Release checklist/)).toHaveAttribute('aria-current', 'true');
    expect(row(/^Release checklist/)).toHaveFocus();
    expect(titleField()).toHaveValue('Release checklist');
    fireEvent.keyDown(row(/^Release checklist/), { key: 'End' });
    expect(row(/^Ý tưởng/)).toHaveFocus();
    fireEvent.keyDown(row(/^Ý tưởng/), { key: 'ArrowDown' });
    expect(row(/^Ý tưởng/)).toHaveAttribute('aria-current', 'true');
    fireEvent.keyDown(row(/^Ý tưởng/), { key: 'Home' });
    expect(row(/^Họp tuần/)).toHaveFocus();
    expect(row(/^Họp tuần/)).toHaveAttribute('tabindex', '0');
  });

  it('shows the empty state when there are no notes yet', async () => {
    mockApi.notesList.mockResolvedValue([]);
    render(<NotesModule />);
    expect(await screen.findByText('No notes yet.')).toBeInTheDocument();
    // The header's primary button and the empty state's own.
    expect(screen.getAllByRole('button', { name: 'New note' })).toHaveLength(2);
    fireEvent.click(screen.getAllByRole('button', { name: 'New note' })[1]);
    await waitFor(() => expect(mockApi.notesCreate).toHaveBeenCalledWith({}));
  });

  it('shows a loading state, then an error state with retry', async () => {
    mockApi.notesList.mockRejectedValueOnce({ code: 'storage', message: 'The database file is locked.' });
    render(<NotesModule />);
    expect(screen.getByRole('status')).toHaveTextContent('Turning the pages…');
    expect(await screen.findByRole('alert')).toHaveTextContent('The database file is locked.');
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('list', { name: 'Notes' })).toBeInTheDocument();
  });
});

describe('creating notes', () => {
  it('N creates an "Untitled" note, opens it and selects its title — but not while typing', async () => {
    await renderNotes();
    const search = screen.getByRole('searchbox', { name: 'Search notes' });
    act(() => search.focus());
    fireEvent.keyDown(search, { key: 'n' });
    act(() => search.blur());
    expect(mockApi.notesCreate).not.toHaveBeenCalled();

    fireEvent.keyDown(document.body, { key: 'n' });
    await waitFor(() => expect(mockApi.notesCreate).toHaveBeenCalledWith({}));
    await waitFor(() => expect(titleField()).toHaveFocus());
    const title = titleField() as HTMLInputElement;
    expect(title).toHaveValue('Untitled');
    expect([title.selectionStart, title.selectionEnd]).toEqual([0, 8]);
    expect(row(/^Untitled/)).toHaveAttribute('aria-current', 'true');
  });

  it('"New note" does the same, and shows every note again after a search', async () => {
    await renderNotes();
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search notes' }), { target: { value: 'release' } });
    await waitFor(() => expect(rows()).toHaveLength(1));
    fireEvent.click(screen.getByRole('button', { name: 'New note' }));
    await waitFor(() => expect(titleField()).toHaveFocus());
    expect(screen.getByRole('searchbox', { name: 'Search notes' })).toHaveValue('');
    await waitFor(() => expect(mockApi.notesList).toHaveBeenLastCalledWith({}));
  });
});

describe('editing', () => {
  it('the title saves on Enter (focus moves to the body) and Escape puts it back', async () => {
    await renderNotes();
    fireEvent.click(row(/^Release checklist/));
    const title = titleField();

    act(() => title.focus());
    fireEvent.change(title, { target: { value: 'Oops' } });
    fireEvent.keyDown(title, { key: 'Escape' });
    expect(title).toHaveValue('Release checklist');
    expect(screen.getByRole('button', { name: 'Edit note' })).toHaveFocus();

    act(() => title.focus());
    fireEvent.change(title, { target: { value: '  Danh sách phát hành ' } });
    fireEvent.keyDown(title, { key: 'Enter' });
    expect(screen.getByRole('button', { name: 'Edit note' })).toHaveFocus();
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenCalledWith('n2', { title: 'Danh sách phát hành' }));
    expect(mockApi.notesUpdate).toHaveBeenCalledTimes(1);
    expect(row(/^Danh sách phát hành/)).toBeInTheDocument();

    // An empty title is not saved; the field shows the stored one again.
    act(() => title.focus());
    fireEvent.change(title, { target: { value: '   ' } });
    act(() => title.blur());
    expect(title).toHaveValue('Danh sách phát hành');
    expect(mockApi.notesUpdate).toHaveBeenCalledTimes(1);
  });

  it('the body autosaves after a pause while typing, and on blur', async () => {
    await renderNotes();
    const area = await openAndType(/^Release checklist/, '# Mới\n\nĐang viết');
    expect(screen.getByText('Saving…')).toBeInTheDocument();
    // The list shows the new text at once.
    expect(within(row(/^Release checklist/)).getByText('Mới Đang viết')).toBeInTheDocument();
    await sleep(SAVE_DEBOUNCE_MS / 2);
    expect(mockApi.notesUpdate).not.toHaveBeenCalled();
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenCalledWith('n2', { body: '# Mới\n\nĐang viết' }), { timeout: SAVE_DEBOUNCE_MS * 2 });
    await waitFor(() => expect(screen.getByText('Edited just now')).toBeInTheDocument());

    fireEvent.change(area, { target: { value: '# Mới\n\nĐang viết tiếp' } });
    fireEvent.blur(area);
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenLastCalledWith('n2', { body: '# Mới\n\nĐang viết tiếp' }));
    expect(screen.getByRole('heading', { name: 'Mới' })).toBeInTheDocument();
    await sleep(SAVE_DEBOUNCE_MS + 100);
    expect(mockApi.notesUpdate).toHaveBeenCalledTimes(2);
  });

  it('switching notes saves what was typed right away (no waiting for the pause)', async () => {
    await renderNotes();
    await openAndType(/^Release checklist/, 'Chưa kịp lưu');
    fireEvent.click(row(/^Ý tưởng/));
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenCalledWith('n2', { body: 'Chưa kịp lưu' }), { timeout: SAVE_DEBOUNCE_MS / 2 });
    expect(titleField()).toHaveValue('Ý tưởng');
    await sleep(SAVE_DEBOUNCE_MS + 100);
    expect(mockApi.notesUpdate).toHaveBeenCalledTimes(1);
  });

  it('leaving the module saves what was typed', async () => {
    await renderAppOnNotes();
    await openAndType(/^Release checklist/, 'Typed, then off to the board');
    fireEvent.click(within(screen.getByRole('navigation', { name: 'Modules' })).getByRole('button', { name: 'Board' }));
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenCalledWith('n2', { body: 'Typed, then off to the board' }), { timeout: SAVE_DEBOUNCE_MS / 2 });
    // The selection is remembered while the app runs.
    fireEvent.click(within(screen.getByRole('navigation', { name: 'Modules' })).getByRole('button', { name: 'Notes' }));
    expect(await screen.findByRole('textbox', { name: 'Title' })).toHaveValue('Release checklist');
  });

  it('a failed save keeps the text and says so', async () => {
    mockApi.notesUpdate.mockRejectedValueOnce({ code: 'invalid', message: 'A note can hold up to 1 MB of text.' });
    await renderNotes();
    const area = await openAndType(/^Release checklist/, 'Quá dài');
    fireEvent.blur(area);
    await waitFor(() => expect(toastTitles()).toEqual(['Could not save the note']));
    expect(useToasts.getState().toasts[0].description).toBe('A note can hold up to 1 MB of text.');
    expect(screen.getByText('Could not save the note', { selector: 'span' })).toBeInTheDocument();
    expect(within(screen.getByRole('article')).getByText('Quá dài')).toBeInTheDocument();
    // The next flush tries again.
    act(() => useNotes.getState().select('n3'));
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenCalledTimes(2));
    expect(mockApi.notesUpdate).toHaveBeenLastCalledWith('n2', { body: 'Quá dài' });
  });

  it('pins and unpins (pinned notes move up)', async () => {
    await renderNotes();
    fireEvent.click(row(/^Release checklist/));
    fireEvent.click(screen.getByRole('button', { name: 'Pin' }));
    expect(rows()[0]).toHaveAccessibleName(/^Release checklist, pinned/);
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenCalledWith('n2', { pinned: true }));
    expect(screen.getByText(/· Pinned/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Unpin' }));
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenLastCalledWith('n2', { pinned: false }));
    expect(rows()[1]).toHaveAccessibleName(/^Release checklist, edited/);
  });
});

describe('trash', () => {
  it('moves a note to the trash, opens its neighbour, and Undo brings it back', async () => {
    await renderNotes();
    fireEvent.click(row(/^Release checklist/));
    fireEvent.click(screen.getByRole('button', { name: 'Move to trash' }));
    await waitFor(() => expect(mockApi.notesDelete).toHaveBeenCalledWith('n2'));
    await waitFor(() => expect(within(list()).queryByRole('button', { name: /^Release checklist/ })).toBeNull());
    expect(row(/^Ý tưởng/)).toHaveAttribute('aria-current', 'true');
    const t = useToasts.getState().toasts.at(-1)!;
    expect(t.title).toBe('“Release checklist” moved to the trash');
    act(() => t.action!.onClick());
    await waitFor(() => expect(mockApi.notesRestore).toHaveBeenCalledWith('n2'));
    await waitFor(() => expect(row(/^Release checklist/)).toHaveAttribute('aria-current', 'true'));
  });

  it('a trashed note is read-only, with Restore', async () => {
    mockApi.notesListTrash.mockResolvedValue([fx.trashedNote]);
    await renderNotes();
    fireEvent.click(screen.getByRole('button', { name: 'Trash' }));
    const trashList = await screen.findByRole('list', { name: 'Notes in the trash' });
    expect(screen.queryByRole('button', { name: 'New note' })).toBeNull();
    fireEvent.click(within(trashList).getByRole('button', { name: /^Old draft/ }));
    expect(screen.getByRole('heading', { name: 'Old draft' })).toBeInTheDocument();
    expect(screen.queryByRole('textbox', { name: 'Title' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Edit note' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Restore' }));
    await waitFor(() => expect(mockApi.notesRestore).toHaveBeenCalledWith('n9'));
    await waitFor(() => expect(toastTitles()).toContain('“Old draft” is back in your notes'));
  });

  it('deletes forever and empties the trash, asking first', async () => {
    mockApi.notesListTrash.mockResolvedValue([fx.trashedNote]);
    mockApi.notesEmptyTrash.mockResolvedValue(1);
    await renderNotes();
    fireEvent.click(screen.getByRole('button', { name: 'Trash' }));
    const trashList = await screen.findByRole('list', { name: 'Notes in the trash' });
    fireEvent.click(within(trashList).getByRole('button', { name: /^Old draft/ }));

    fireEvent.click(screen.getByRole('button', { name: 'Delete forever' }));
    let dialog = await screen.findByRole('dialog', { name: 'Delete this note forever?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(mockApi.notesPurge).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Delete forever' }));
    dialog = await screen.findByRole('dialog', { name: 'Delete this note forever?' });
    expect(dialog).toHaveTextContent('“Old draft” will be gone for good.');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete forever' }));
    await waitFor(() => expect(mockApi.notesPurge).toHaveBeenCalledWith('n9'));
    expect(await screen.findByText('The trash is empty. Nice and tidy.')).toBeInTheDocument();

    act(() => useNotes.setState({ trash: [fx.trashedNote] }));
    fireEvent.click(screen.getByRole('button', { name: 'Empty trash' }));
    dialog = await screen.findByRole('dialog', { name: 'Empty the trash?' });
    expect(dialog).toHaveTextContent('One note will be deleted for good.');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Empty trash' }));
    await waitFor(() => expect(mockApi.notesEmptyTrash).toHaveBeenCalled());
    expect(toastTitles()).toContain('1 note deleted for good');
    expect(await screen.findByText('The trash is empty. Nice and tidy.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Back to notes' }));
    expect(await screen.findByRole('list', { name: 'Notes' })).toBeInTheDocument();
  });
});

describe('search', () => {
  it('is debounced, goes through notes_list and has a no-results state', async () => {
    await renderNotes();
    mockApi.notesList.mockClear();
    const search = screen.getByRole('searchbox', { name: 'Search notes' });
    fireEvent.change(search, { target: { value: 'r' } });
    fireEvent.change(search, { target: { value: 'release' } });
    expect(mockApi.notesList).not.toHaveBeenCalled();
    await waitFor(() => expect(mockApi.notesList).toHaveBeenCalledWith({ text: 'release' }));
    expect(mockApi.notesList).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(rows()).toHaveLength(1));

    mockApi.notesList.mockResolvedValueOnce([]);
    fireEvent.change(search, { target: { value: 'không có' } });
    expect(await screen.findByText('No note matches.')).toBeInTheDocument();
    expect(screen.getByText('Nothing has “không có” in it.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Clear search' }));
    await waitFor(() => expect(mockApi.notesList).toHaveBeenLastCalledWith({}));
    await waitFor(() => expect(rows()).toHaveLength(3));
  });
});

describe('files', () => {
  it('imports .md files picked in the dialog (and does nothing when cancelled)', async () => {
    await renderNotes();
    fireEvent.click(screen.getByRole('button', { name: 'Import .md' }));
    await waitFor(() => expect(mockApi.pickMarkdownFiles).toHaveBeenCalledTimes(1));
    expect(mockApi.notesImport).not.toHaveBeenCalled();

    const paths = ['/home/me/Kế hoạch.md', '/home/me/todo.md'];
    const imported = [note({ id: 'i1', title: 'Kế hoạch', updatedAt: Date.now() }), note({ id: 'i2', title: 'todo', updatedAt: Date.now() })];
    mockApi.pickMarkdownFiles.mockResolvedValueOnce(paths);
    mockApi.notesImport.mockResolvedValueOnce(imported);
    mockApi.notesList.mockResolvedValue([fx.notes[0], ...imported, ...fx.notes.slice(1)]);
    fireEvent.click(screen.getByRole('button', { name: 'Import .md' }));
    await waitFor(() => expect(mockApi.notesImport).toHaveBeenCalledWith(paths));
    await waitFor(() => expect(row(/^Kế hoạch/)).toHaveAttribute('aria-current', 'true'));
    expect(toastTitles()).toEqual(['Imported 2 notes']);
  });

  it('says which file could not be imported', async () => {
    mockApi.pickMarkdownFiles.mockResolvedValueOnce(['/home/me/photo.md']);
    mockApi.notesImport.mockRejectedValueOnce({ code: 'invalid', message: '“photo.md” is not a text file. Nothing was imported.' });
    await renderNotes();
    fireEvent.click(screen.getByRole('button', { name: 'Import .md' }));
    await waitFor(() => expect(toastTitles()).toEqual(['Could not import']));
    expect(useToasts.getState().toasts[0].description).toBe('“photo.md” is not a text file. Nothing was imported.');
  });

  it('exports the saved note to the picked file (and does nothing when cancelled)', async () => {
    await renderNotes();
    await openAndType(/^Release checklist/, 'Bản cuối');
    fireEvent.click(screen.getByRole('button', { name: 'Export .md' }));
    await waitFor(() => expect(mockApi.pickSavePath).toHaveBeenCalledWith('Release checklist.md'));
    // What was typed is saved before the file is written.
    expect(mockApi.notesUpdate).toHaveBeenCalledWith('n2', { body: 'Bản cuối' });
    expect(mockApi.notesUpdate.mock.invocationCallOrder[0]).toBeLessThan(mockApi.pickSavePath.mock.invocationCallOrder[0]);
    expect(mockApi.notesExport).not.toHaveBeenCalled();

    mockApi.pickSavePath.mockResolvedValueOnce('/home/me/Documents/release.md');
    fireEvent.click(screen.getByRole('button', { name: 'Export .md' }));
    await waitFor(() => expect(mockApi.notesExport).toHaveBeenCalledWith('n2', '/home/me/Documents/release.md'));
    expect(toastTitles()).toEqual(['Saved release.md']);
  });

  it('without file dialogs (browser preview) import and export are disabled', async () => {
    mockApi.canPickFiles.mockReturnValue(false);
    await renderNotes();
    expect(screen.getByRole('button', { name: 'Import .md' })).toBeDisabled();
    fireEvent.click(row(/^Release checklist/));
    expect(screen.getByRole('button', { name: 'Export .md' })).toBeDisabled();
  });
});

describe('external changes', () => {
  it('data-changed reloads the list and the open note but keeps the text being typed', async () => {
    await renderAppOnNotes();
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));
    const area = await openAndType(/^Release checklist/, 'Đang gõ dở');

    // Claude renamed the note and rewrote its body meanwhile.
    const remote = note({ title: 'Renamed by Claude', body: 'Claude wrote this', updatedAt: Date.now() });
    mockApi.notesList.mockResolvedValue([fx.notes[0], remote, fx.notes[2]]);
    const calls = mockApi.notesList.mock.calls.length;
    act(() => mocks.dataChangedHandler!());
    await waitFor(() => expect(mockApi.notesList.mock.calls.length).toBe(calls + 1));
    await waitFor(() => expect(titleField()).toHaveValue('Renamed by Claude'));
    expect(row(/^Renamed by Claude/)).toBeInTheDocument();
    expect(area).toHaveValue('Đang gõ dở');
    expect(screen.getByRole('textbox', { name: 'Note' })).toBe(area);

    // Last writer wins: the typing is saved over Claude's text.
    fireEvent.blur(area);
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenCalledWith('n2', { body: 'Đang gõ dở' }));
  });

  it('data-changed keeps a title being edited, and shows other changes', async () => {
    await renderAppOnNotes();
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));
    fireEvent.click(row(/^Release checklist/));
    const title = titleField();
    act(() => title.focus());
    fireEvent.change(title, { target: { value: 'Tiêu đề đang sửa' } });

    mockApi.notesList.mockResolvedValue([fx.notes[0], note({ title: 'Renamed by Claude', body: 'New body from Claude' }), fx.notes[2]]);
    act(() => mocks.dataChangedHandler!());
    expect(await within(screen.getByRole('article')).findByText('New body from Claude')).toBeInTheDocument();
    expect(title).toHaveValue('Tiêu đề đang sửa');
    fireEvent.keyDown(title, { key: 'Enter' });
    await waitFor(() => expect(mockApi.notesUpdate).toHaveBeenCalledWith('n2', { title: 'Tiêu đề đang sửa' }));
  });

  it('data-changed: an open note trashed elsewhere says so', async () => {
    await renderAppOnNotes();
    await waitFor(() => expect(mocks.dataChangedHandler).toBeTypeOf('function'));
    fireEvent.click(row(/^Release checklist/));
    mockApi.notesList.mockResolvedValue([fx.notes[0], fx.notes[2]]);
    mockApi.notesGet.mockResolvedValue(note({ deleted: true }));
    act(() => mocks.dataChangedHandler!());
    expect(await screen.findByText('This note is no longer here.')).toBeInTheDocument();
    expect(mockApi.notesGet).toHaveBeenCalledWith('n2');
  });

  it('profile-changed drops everything at once and loads the other database', async () => {
    await renderAppOnNotes();
    await waitFor(() => expect(mocks.profileChangedHandler).toBeTypeOf('function'));
    fireEvent.click(row(/^Release checklist/));
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search notes' }), { target: { value: 'release' } });

    let finish!: (notes: Note[]) => void;
    mockApi.notesList.mockImplementation(() => new Promise((resolve) => (finish = resolve)));
    act(() => mocks.profileChangedHandler!());
    // Nothing from the previous database stays on screen while the other one loads.
    expect(screen.queryByText('Release checklist')).toBeNull();
    expect(screen.queryByRole('textbox', { name: 'Title' })).toBeNull();
    expect(screen.getByRole('searchbox', { name: 'Search notes' })).toHaveValue('');
    expect(screen.getByRole('status')).toHaveTextContent('Turning the pages…');

    await act(async () => finish([note({ id: 'a1', title: 'Account note' })]));
    expect(await screen.findByRole('button', { name: /^Account note/ })).toBeInTheDocument();
    expect(screen.getByText('Pick a note, or start a new one.')).toBeInTheDocument();
    expect(mockApi.notesList).toHaveBeenLastCalledWith({});
  });
});
