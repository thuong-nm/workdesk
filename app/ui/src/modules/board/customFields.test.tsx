import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useBoard } = await import('./store');
const { useApp } = await import('@/stores/app');
const { useToasts } = await import('@/stores/toasts');
const { BoardModule } = await import('./BoardModule');
const { FieldsSettings } = await import('./components/FieldsSettings');
const { Toaster } = await import('@/components/ui/Toaster');
const { App } = await import('@/App');
const { formatDay } = await import('@/lib/dates');
const fx = await import('@/test/fixtures');

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  useBoard.setState(useBoard.getInitialState(), true);
  useApp.setState(useApp.getInitialState(), true);
  useToasts.setState({ toasts: [] });
});

const withValues = (id: string, values: Record<string, unknown>) =>
  fx.tasks.map((t) => (t.id === id ? { ...t, values: values as (typeof t)['values'] } : t));

describe('Settings → Board → Fields', () => {
  async function renderSettings() {
    render(
      <>
        <FieldsSettings />
        <Toaster />
      </>,
    );
    return screen.findByRole('list', { name: 'Fields' });
  }
  const names = (list: HTMLElement) => within(list).getAllByRole('textbox').map((i) => (i as HTMLInputElement).value);

  it('lists the active fields in order, each with its kind', async () => {
    const list = await renderSettings();
    expect(names(list)).toEqual(['Priority', 'Estimate', 'Area', 'Reviewed', 'Release', 'Spec', 'Customer']);
    expect(within(list).getAllByRole('listitem')[2]).toHaveTextContent('Multi-select');
    expect(screen.getByRole('switch', { name: 'Show Priority on cards' })).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByRole('switch', { name: 'Show Spec on cards' })).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByRole('button', { name: 'Move Priority up' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Move Customer down' })).toBeDisabled();
  });

  it('adds a field with a name and a kind', async () => {
    const list = await renderSettings();
    fireEvent.change(screen.getByLabelText('New field name'), { target: { value: '  Effort ' } });
    fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'number' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add field' }));
    await waitFor(() => expect(names(list)).toContain('Effort'));
    expect(mockApi.boardCreateField).toHaveBeenCalledWith({ name: 'Effort', kind: 'number' });
    expect(screen.getByLabelText('New field name')).toHaveValue('');
  });

  it('shows why a field was not added (the 50-field limit, a name already used) and keeps the name', async () => {
    await renderSettings();
    mockApi.boardCreateField.mockRejectedValueOnce({ code: 'invalid', message: 'A board has at most 50 fields.' });
    fireEvent.change(screen.getByLabelText('New field name'), { target: { value: 'One more' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add field' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('A board has at most 50 fields.');
    expect(screen.getByLabelText('New field name')).toHaveValue('One more');

    mockApi.boardCreateField.mockRejectedValueOnce({ code: 'conflict', message: 'A field named “Priority” already exists.' });
    fireEvent.change(screen.getByLabelText('New field name'), { target: { value: 'Priority' } });
    expect(screen.queryByRole('alert')).toBeNull(); // typing clears the old error
    fireEvent.click(screen.getByRole('button', { name: 'Add field' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('A field named “Priority” already exists.');
  });

  it('renames on blur; an empty name puts the old one back', async () => {
    await renderSettings();
    const input = screen.getByRole('textbox', { name: 'Rename Customer' });
    fireEvent.change(input, { target: { value: 'Client' } });
    fireEvent.blur(input);
    await waitFor(() => expect(mockApi.boardUpdateField).toHaveBeenCalledWith('f-cust', { name: 'Client' }));
    expect(await screen.findByRole('textbox', { name: 'Rename Client' })).toBeInTheDocument();

    const spec = screen.getByRole('textbox', { name: 'Rename Spec' });
    fireEvent.change(spec, { target: { value: '  ' } });
    fireEvent.blur(spec);
    expect(spec).toHaveValue('Spec');
    expect(mockApi.boardUpdateField).toHaveBeenCalledTimes(1);
  });

  it('toggles "Show on card"', async () => {
    await renderSettings();
    fireEvent.click(screen.getByRole('switch', { name: 'Show Spec on cards' }));
    await waitFor(() => expect(mockApi.boardUpdateField).toHaveBeenCalledWith('f-spec', { showOnCard: true }));
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Show Spec on cards' })).toHaveAttribute('aria-checked', 'true'));
  });

  it('moves a field up and down; a failed move goes back and says so', async () => {
    const list = await renderSettings();
    fireEvent.click(screen.getByRole('button', { name: 'Move Estimate up' }));
    expect(names(list).slice(0, 2)).toEqual(['Estimate', 'Priority']);
    await waitFor(() => expect(mockApi.boardMoveField).toHaveBeenCalledWith('f-est', { kind: 'before', value: 'f-pri' }));

    mockApi.boardMoveField.mockRejectedValueOnce({ code: 'storage', message: 'The database file is locked.' });
    fireEvent.click(screen.getByRole('button', { name: 'Move Customer up' }));
    await waitFor(() => expect(mockApi.boardMoveField).toHaveBeenLastCalledWith('f-cust', { kind: 'before', value: 'f-spec' }));
    expect(await screen.findByText('Could not move the field')).toBeInTheDocument();
    expect(names(list).slice(-2)).toEqual(['Spec', 'Customer']);
  });

  it('edits the options of a select: add, rename, recolour, remove (the full list each time)', async () => {
    await renderSettings();
    fireEvent.click(screen.getByRole('button', { name: 'Options of Priority' }));
    const options = screen.getByRole('group', { name: 'Options of Priority' });
    const high = { id: 'o-high', name: 'High', color: 'red' };
    const low = { id: 'o-low', name: 'Low', color: 'green' };

    fireEvent.change(within(options).getByLabelText('New option'), { target: { value: 'Medium' } });
    fireEvent.click(within(options).getByRole('button', { name: 'Add option' }));
    await waitFor(() => expect(mockApi.boardUpdateField).toHaveBeenCalledWith('f-pri', { options: [high, low, { name: 'Medium', color: 'yellow' }] }));
    await waitFor(() => expect(within(options).getByLabelText('New option')).toHaveValue(''));
    expect(within(options).getByRole('textbox', { name: 'Rename option Medium' })).toBeInTheDocument();
    mockApi.boardUpdateField.mockClear();

    const rename = within(options).getByRole('textbox', { name: 'Rename option High' });
    fireEvent.change(rename, { target: { value: 'Urgent' } });
    fireEvent.blur(rename);
    await waitFor(() => expect(mockApi.boardUpdateField).toHaveBeenCalledTimes(1));
    expect(mockApi.boardUpdateField.mock.calls[0]![1].options![0]).toEqual({ ...high, name: 'Urgent' });
    mockApi.boardUpdateField.mockClear();

    fireEvent.click(await within(options).findByRole('button', { name: 'Colour of Low' }));
    fireEvent.click(within(options).getByRole('radio', { name: 'Blue' }));
    await waitFor(() => expect(mockApi.boardUpdateField).toHaveBeenCalledTimes(1));
    expect(mockApi.boardUpdateField.mock.calls[0]![1].options![1]).toEqual({ ...low, color: 'blue' });
    mockApi.boardUpdateField.mockClear();

    fireEvent.click(within(options).getByRole('button', { name: 'Remove option Low' }));
    await waitFor(() => expect(mockApi.boardUpdateField).toHaveBeenCalledTimes(1));
    expect(mockApi.boardUpdateField.mock.calls[0]![1].options!.map((o: { name: string }) => o.name)).toEqual(['Urgent', 'Medium']);
  });

  it('only select kinds have options', async () => {
    await renderSettings();
    expect(screen.getByRole('button', { name: 'Options of Area' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Options of Estimate' })).toBeNull();
  });

  it('deletes a field after asking; it moves to "Deleted fields" and can be restored', async () => {
    const list = await renderSettings();
    expect(screen.getByText('Deleted fields (1)')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Delete field Customer' }));
    const dialog = screen.getByRole('dialog', { name: 'Delete the field “Customer”?' });
    expect(dialog).toHaveTextContent('Its values are kept');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(names(list)).not.toContain('Customer'));
    expect(mockApi.boardDeleteField).toHaveBeenCalledWith('f-cust');
    const deleted = screen.getByRole('list', { name: 'Deleted fields (2)' });
    expect(within(deleted).getByText('Customer')).toBeInTheDocument();

    // Restore: the fields and the tasks (with the field's values) are loaded again.
    mockApi.boardListFields.mockImplementation(async (all?: boolean) => fx.fields.map((f) => ({ ...f, deleted: false })).filter((f) => all || !f.deleted));
    const tasksBefore = mockApi.boardListTasks.mock.calls.length;
    fireEvent.click(within(deleted).getByRole('button', { name: 'Restore Old' }));
    await waitFor(() => expect(names(list)).toContain('Old'));
    expect(mockApi.boardRestoreField).toHaveBeenCalledWith('f-old');
    expect(mockApi.boardListTasks.mock.calls.length).toBeGreaterThan(tasksBefore);
  });

  it('cancelling the delete keeps the field', async () => {
    await renderSettings();
    fireEvent.click(screen.getByRole('button', { name: 'Delete field Spec' }));
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(mockApi.boardDeleteField).not.toHaveBeenCalled();
    expect(screen.getByRole('textbox', { name: 'Rename Spec' })).toBeInTheDocument();
  });

  it('fields that fail to load do not stop the board; Settings says so with a retry', async () => {
    mockApi.boardListFields.mockRejectedValue({ code: 'unknown', message: 'unknown command board_list_fields' });
    render(<BoardModule />);
    expect(await screen.findByText('Sửa lỗi tiếng Việt')).toBeInTheDocument();
    render(<FieldsSettings />);
    expect(await screen.findByText("Couldn't load the fields.")).toBeInTheDocument();
    mockApi.boardListFields.mockImplementation(async (all?: boolean) => fx.fields.filter((f) => all || !f.deleted));
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('list', { name: 'Fields' })).toBeInTheDocument();
  });
});

describe('task panel properties', () => {
  async function openTask(title = 'Sửa lỗi tiếng Việt') {
    render(
      <>
        <BoardModule />
        <Toaster />
      </>,
    );
    fireEvent.click(await screen.findByText(title));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    return within(panel).getByRole('region', { name: 'Fields' });
  }

  it('shows every active field as a row, in order (deleted ones left out)', async () => {
    const props = await openTask();
    const labels = Array.from(props.querySelectorAll('label')).map((l) => l.textContent);
    expect(labels).toEqual(['Priority', 'Estimate', 'Area', 'Reviewed', 'Release', 'Spec', 'Customer']);
  });

  it('text: saved on blur, trimmed; empty clears', async () => {
    const props = await openTask();
    const input = within(props).getByLabelText('Customer');
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: ' ACME ' } });
    fireEvent.blur(input);
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenCalledWith('k1', 'f-cust', 'ACME'));
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.blur(input);
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenLastCalledWith('k1', 'f-cust', null));
  });

  it('number: saved as a number on Enter; empty clears', async () => {
    const props = await openTask();
    const input = within(props).getByLabelText('Estimate');
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: '2.5' } });
    fireEvent.blur(input);
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenCalledWith('k1', 'f-est', 2.5));
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.blur(input);
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenLastCalledWith('k1', 'f-est', null));
  });

  it('link: saved, and opened with the open-link button', async () => {
    const props = await openTask();
    expect(within(props).queryByRole('button', { name: 'Open link' })).toBeNull();
    const input = within(props).getByLabelText('Spec');
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: 'https://example.com/spec' } });
    fireEvent.blur(input);
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenCalledWith('k1', 'f-spec', 'https://example.com/spec'));
    fireEvent.click(within(props).getByRole('button', { name: 'Open link' }));
    expect(mockApi.openUrl).toHaveBeenCalledWith('https://example.com/spec');
  });

  it('date: saved as YYYY-MM-DD; empty clears', async () => {
    const props = await openTask();
    const input = within(props).getByLabelText('Release');
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: '2026-12-24' } });
    fireEvent.blur(input);
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenCalledWith('k1', 'f-rel', '2026-12-24'));
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.blur(input);
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenLastCalledWith('k1', 'f-rel', null));
  });

  it('checkbox: ticks and unticks (unticked is saved as false)', async () => {
    const props = await openTask();
    const box = within(props).getByRole('checkbox', { name: 'Reviewed' });
    expect(box).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(box);
    expect(box).toHaveAttribute('aria-checked', 'true');
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenCalledWith('k1', 'f-ok', true));
    fireEvent.click(box);
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenLastCalledWith('k1', 'f-ok', false));
  });

  it('select: choose an option from the list, then clear it', async () => {
    const props = await openTask();
    const trigger = within(props).getByRole('button', { name: 'Priority' });
    expect(trigger).toHaveTextContent('Empty');
    fireEvent.click(trigger);
    const pop = screen.getByRole('dialog', { name: 'Choose Priority' });
    expect(within(pop).getByRole('button', { name: 'Clear' })).toBeDisabled();
    fireEvent.click(within(pop).getByRole('button', { name: 'High' }));
    expect(screen.queryByRole('dialog', { name: 'Choose Priority' })).toBeNull();
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenCalledWith('k1', 'f-pri', 'o-high'));
    expect(trigger).toHaveTextContent('High');
    // The panel stays open: the popover is not "outside".
    expect(screen.getByRole('complementary', { name: 'Task details' })).toBeInTheDocument();

    fireEvent.click(trigger);
    expect(within(screen.getByRole('dialog', { name: 'Choose Priority' })).getByRole('button', { name: 'High' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenLastCalledWith('k1', 'f-pri', null));
    expect(trigger).toHaveTextContent('Empty');
  });

  it('multi-select: toggles chips; the list keeps the option order; the last one off clears', async () => {
    const props = await openTask();
    const group = within(props).getByRole('group', { name: 'Area' });
    fireEvent.click(within(group).getByRole('button', { name: 'Rust' }));
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenCalledWith('k1', 'f-area', ['o-rust']));
    expect(within(group).getByRole('button', { name: 'Rust' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(within(group).getByRole('button', { name: 'Giao diện' }));
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenLastCalledWith('k1', 'f-area', ['o-ui', 'o-rust']));
    fireEvent.click(within(group).getByRole('button', { name: 'Rust' }));
    fireEvent.click(within(group).getByRole('button', { name: 'Giao diện' }));
    await waitFor(() => expect(mockApi.boardSetFieldValue).toHaveBeenLastCalledWith('k1', 'f-area', null));
  });

  it('a value that is not saved goes back and says so', async () => {
    mockApi.boardSetFieldValue.mockRejectedValueOnce({ code: 'invalid', message: 'The option does not belong to the field.' });
    const props = await openTask();
    const box = within(props).getByRole('checkbox', { name: 'Reviewed' });
    fireEvent.click(box);
    expect(await screen.findByText('Could not save the value')).toBeInTheDocument();
    expect(screen.getByText('The option does not belong to the field.')).toBeInTheDocument();
    expect(box).toHaveAttribute('aria-checked', 'false');
  });

  it('shows the values the task already has', async () => {
    mockApi.boardListTasks.mockResolvedValue(withValues('k1', { 'f-pri': 'o-low', 'f-est': 3, 'f-ok': true, 'f-cust': 'ACME', 'f-area': ['o-ui'] }));
    const props = await openTask();
    expect(within(props).getByRole('button', { name: 'Priority' })).toHaveTextContent('Low');
    expect(within(props).getByLabelText('Estimate')).toHaveValue(3);
    expect(within(props).getByRole('checkbox', { name: 'Reviewed' })).toHaveAttribute('aria-checked', 'true');
    expect(within(props).getByLabelText('Customer')).toHaveValue('ACME');
    expect(within(props).getByRole('button', { name: 'Giao diện' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('"Add field" opens Settings → Board → Fields', async () => {
    render(<App />);
    fireEvent.click(await screen.findByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    fireEvent.click(within(panel).getByRole('button', { name: 'Add field' }));
    expect(useApp.getState().view).toEqual({ kind: 'settings', section: 'fields' });
    expect(await screen.findByRole('tab', { name: 'Board' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('heading', { name: 'Fields' })).toBeInTheDocument();
  });
});

describe('field chips on cards', () => {
  const cardOf = (title: string) => screen.getByText(title).closest('[data-task-id]') as HTMLElement;

  it('shows the "show on card" fields that have a value; hides the rest', async () => {
    mockApi.boardListTasks.mockResolvedValue(
      withValues('k1', { 'f-pri': 'o-high', 'f-est': 3, 'f-area': ['o-rust', 'o-ui'], 'f-ok': true, 'f-rel': '2026-12-24', 'f-spec': 'https://x.dev', 'f-cust': 'ACME' }),
    );
    render(<BoardModule />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    const card = cardOf('Sửa lỗi tiếng Việt');
    expect(within(card).getByTitle('Priority: High')).toHaveTextContent('High');
    expect(within(card).getByTitle('Estimate: 3')).toHaveTextContent('Estimate:3');
    expect(within(card).getByTitle('Area: Giao diện')).toBeInTheDocument();
    expect(within(card).getByTitle('Area: Rust')).toBeInTheDocument();
    expect(within(card).getByTitle('Reviewed')).toHaveTextContent('Reviewed');
    expect(within(card).getByTitle('Release: 2026-12-24')).toHaveTextContent(`Release:${formatDay('2026-12-24')}`);
    // Not marked "Show on card".
    expect(within(card).queryByTitle(/^Spec/)).toBeNull();
    expect(within(card).queryByTitle(/^Customer/)).toBeNull();
    // A card without values has no chips.
    expect(within(cardOf('Viết tài liệu')).queryByTitle(/^Priority/)).toBeNull();
  });

  it('turning "Show on card" on or off shows or hides the chip', async () => {
    mockApi.boardListTasks.mockResolvedValue(withValues('k1', { 'f-cust': 'ACME', 'f-pri': 'o-high' }));
    render(<BoardModule />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    expect(within(cardOf('Sửa lỗi tiếng Việt')).queryByTitle('Customer: ACME')).toBeNull();
    act(() => useBoard.setState((s) => ({ fields: s.fields.map((f) => ({ ...f, showOnCard: f.id === 'f-cust' })) })));
    expect(within(cardOf('Sửa lỗi tiếng Việt')).getByTitle('Customer: ACME')).toHaveTextContent('Customer:ACME');
    expect(within(cardOf('Sửa lỗi tiếng Việt')).queryByTitle('Priority: High')).toBeNull();
  });

  it('a value set in the panel shows on the card at once', async () => {
    render(<BoardModule />);
    fireEvent.click(await screen.findByText('Sửa lỗi tiếng Việt'));
    const panel = await screen.findByRole('complementary', { name: 'Task details' });
    fireEvent.click(within(panel).getByRole('checkbox', { name: 'Reviewed' }));
    expect(within(cardOf('Sửa lỗi tiếng Việt')).getByTitle('Reviewed')).toBeInTheDocument();
  });
});

describe('sorting by a field (board header)', () => {
  const titlesIn = (name: string) =>
    Array.from(screen.getByRole('region', { name }).querySelectorAll('[data-task-id]')).map((c) => c.getAttribute('data-task-id'));

  it('sorts by the chosen field and remembers it; falls back to the default when the field is deleted', async () => {
    mockApi.boardListTasks.mockResolvedValue(
      fx.tasks.map((t) => (t.id === 'k2' ? { ...t, values: { 'f-est': 1 } } : t.id === 'k1' ? { ...t, values: { 'f-est': 5 } } : t)),
    );
    render(<BoardModule />);
    await screen.findByText('Sửa lỗi tiếng Việt');
    const select = screen.getByLabelText('Sort by');
    fireEvent.change(select, { target: { value: 'field:f-est' } });
    expect(titlesIn('Pending')).toEqual(['k2', 'k1']);
    expect(localStorage.getItem('workdesk.board.sort')).toBe('field:f-est');

    await act(() => useBoard.getState().deleteField('f-est'));
    expect(select).toHaveValue('due');
    // The stored choice stays: restoring the field brings the sort back.
    expect(localStorage.getItem('workdesk.board.sort')).toBe('field:f-est');
  });
});
