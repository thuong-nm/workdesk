import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Task } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const fx = await import('@/test/fixtures');
const { SEARCH_DEBOUNCE_MS, useBoard } = await import('./store');
const { useApp } = await import('@/stores/app');
const { useToasts } = await import('@/stores/toasts');
const { BoardModule } = await import('./BoardModule');
const { COLUMN_LIMITS_KEY, readColumnLimits } = await import('./columnLimits');

/** jsdom has no IntersectionObserver. Each one is kept, so a test can scroll a column's "Loading more…" line into sight. */
class FakeObserver {
  static live = new Set<FakeObserver>();
  readonly targets: Element[] = [];
  constructor(readonly callback: IntersectionObserverCallback) {}
  observe(el: Element) {
    this.targets.push(el);
    FakeObserver.live.add(this);
  }
  disconnect() {
    FakeObserver.live.delete(this);
  }
  unobserve() {}
  takeRecords() {
    return [];
  }
}

/** 45 tasks in Pending (newest first, so the default sort shows Task 1 … Task 45), one in Inprocess. */
const many: Task[] = Array.from({ length: 45 }, (_, i) => ({
  ...fx.tasks[1],
  id: `m${i + 1}`,
  title: `Task ${i + 1}`,
  sortKey: String(i + 1).padStart(3, '0'),
  updatedAt: 1_000_000 - i,
}));
const other = fx.tasks[2];

beforeEach(() => {
  localStorage.clear();
  resetMockApi();
  mockApi.boardListTasks.mockResolvedValue([...many, other]);
  mockApi.boardListColumns.mockResolvedValue(fx.columns.map((c) => ({ ...c, taskCount: c.id === 'c1' ? 45 : c.id === 'c2' ? 1 : 0 })));
  useBoard.setState(useBoard.getInitialState(), true);
  useApp.setState(useApp.getInitialState(), true);
  useToasts.setState({ toasts: [] });
  FakeObserver.live.clear();
  vi.stubGlobal('IntersectionObserver', FakeObserver);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

const column = (name: string) => screen.getByRole('region', { name });
/** Titles of the cards a column draws, in order. */
const drawn = (name: string) =>
  Array.from(column(name).querySelectorAll<HTMLElement>('[data-task-id]')).map((el) => within(el).getByText(/^Task \d+$|Kéo thả thẻ/).textContent);

async function renderBoard() {
  const utils = render(<BoardModule />);
  await screen.findByText('Task 1');
  return utils;
}

/** The column was scrolled near its bottom: its "Loading more…" line comes into sight. */
function scrollDown(name: string) {
  const line = within(column(name)).getByText('Loading more…');
  const watching = [...FakeObserver.live].filter((o) => o.targets.includes(line));
  expect(watching).toHaveLength(1);
  act(() => {
    for (const o of watching) o.callback([{ isIntersecting: true, target: line } as unknown as IntersectionObserverEntry], o as unknown as IntersectionObserver);
  });
}

describe('a long column', () => {
  it('draws its first 20 cards; the header still counts all of them', async () => {
    await renderBoard();
    expect(drawn('Pending')).toEqual(many.slice(0, 20).map((t) => t.title));
    expect(within(column('Pending')).getByLabelText('45 tasks')).toHaveTextContent('45');
    expect(within(column('Pending')).getByText('Loading more…')).toBeInTheDocument();
    // A short column draws everything, with no line under it.
    expect(drawn('Inprocess')).toEqual(['Kéo thả thẻ']);
    expect(within(column('Inprocess')).queryByText('Loading more…')).toBeNull();
  });

  it('scrolled near its bottom, it draws 20 more, until all are there', async () => {
    await renderBoard();
    scrollDown('Pending');
    expect(drawn('Pending')).toHaveLength(40);
    scrollDown('Pending');
    expect(drawn('Pending')).toEqual(many.map((t) => t.title));
    expect(within(column('Pending')).queryByText('Loading more…')).toBeNull();
    expect(within(column('Pending')).getByLabelText('45 tasks')).toBeInTheDocument();
  });

  it('draws its first cards again when the sort, the search, a filter or the board changes', async () => {
    await renderBoard();
    const again = async (change: () => unknown) => {
      scrollDown('Pending');
      expect(drawn('Pending')).toHaveLength(40);
      await act(async () => {
        await change();
        // The search waits for typing to pause before it asks again.
        await new Promise((r) => setTimeout(r, SEARCH_DEBOUNCE_MS + 20));
      });
      expect(drawn('Pending')).toHaveLength(20);
    };
    await again(() => useBoard.getState().setSort('title'));
    await again(() => useBoard.getState().setSort('due'));
    await again(() => useBoard.getState().setSearchText('Task'));
    await again(() => useBoard.getState().setFilter({ taskType: 't1' }));
    await again(() => useBoard.getState().clearFilters());
    await again(() => useBoard.getState().resetForProject());
  });

  it('opening a task below the drawn cards draws down to it and scrolls it into view', async () => {
    const scrolled = vi.fn();
    Element.prototype.scrollIntoView = scrolled;
    await renderBoard();
    expect(screen.queryByText('Task 33')).toBeNull();
    // As the search palette or a link would.
    act(() => useBoard.getState().select('m33'));
    expect(drawn('Pending')).toHaveLength(33);
    expect(await screen.findByDisplayValue('Task 33')).toBeInTheDocument();
    const card = column('Pending').querySelector('[data-task-id="m33"]');
    expect(card).toHaveTextContent('Task 33');
    expect(scrolled).toHaveBeenCalledWith({ block: 'nearest', inline: 'nearest' });
    expect(scrolled.mock.contexts.at(-1)).toBe(card);
    // Closing the panel leaves the column as it is.
    act(() => useBoard.getState().select(null));
    expect(drawn('Pending')).toHaveLength(33);
  });
});

describe('"Tasks shown" in the column menu', () => {
  const openMenu = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.click(screen.getByRole('button', { name: 'Actions for Pending' }));
    return screen.getByLabelText('Tasks shown');
  };

  it('is 20 by default; a whole number from 1 to 500 is saved for this computer and kept after a restart', async () => {
    const user = userEvent.setup();
    const { unmount } = await renderBoard();
    const field = await openMenu(user);
    expect(field).toHaveValue(20);
    expect(screen.getByText('Shown at first; scroll down for more. On this computer only.')).toBeInTheDocument();

    for (const bad of ['0', '501', '1000', '']) {
      await user.clear(field);
      await user.type(field, `${bad}{Enter}`);
      expect(screen.getByRole('alert')).toHaveTextContent('Enter a whole number from 1 to 500.');
      expect(field).toHaveAttribute('aria-invalid', 'true');
      expect(drawn('Pending')).toHaveLength(20);
    }
    expect(localStorage.getItem(COLUMN_LIMITS_KEY)).toBeNull();

    await user.clear(field);
    await user.type(field, '5{Enter}');
    expect(screen.queryByRole('dialog', { name: 'Actions for Pending' })).toBeNull();
    expect(drawn('Pending')).toEqual(['Task 1', 'Task 2', 'Task 3', 'Task 4', 'Task 5']);
    expect(JSON.parse(localStorage.getItem(COLUMN_LIMITS_KEY) ?? '')).toEqual({ c1: 5 });
    // Scrolling draws 5 more; other columns keep the default.
    scrollDown('Pending');
    expect(drawn('Pending')).toHaveLength(10);
    expect(useBoard.getState().columnLimits).toEqual({ c1: 5 });

    // The app starts again: the limit is read back from this computer.
    unmount();
    useBoard.setState({ ...useBoard.getInitialState(), columnLimits: readColumnLimits() }, true);
    await renderBoard();
    expect(drawn('Pending')).toHaveLength(5);
  });

  it('a valid number typed there counts when the menu is closed by a press outside', async () => {
    const user = userEvent.setup();
    await renderBoard();
    const field = await openMenu(user);
    await user.clear(field);
    await user.type(field, '12');
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole('dialog', { name: 'Actions for Pending' })).toBeNull();
    expect(drawn('Pending')).toHaveLength(12);
    expect(JSON.parse(localStorage.getItem(COLUMN_LIMITS_KEY) ?? '')).toEqual({ c1: 12 });
  });
});

describe('drag and drop in a long column (manual order)', () => {
  const first20 = many.slice(0, 20).map((t) => t.id);

  it('only the drawn cards can be dragged', async () => {
    await renderBoard();
    expect(column('Pending').querySelectorAll('[aria-roledescription="task card"]')).toHaveLength(20);
  });

  it('a card dropped below the drawn ones lands right after the last of them, and stays in sight', async () => {
    await renderBoard();
    useBoard.setState({ sort: 'manual' });
    mockApi.boardMoveTask.mockResolvedValue({ ...other, columnId: 'c1', columnName: 'Pending' });
    await act(() => useBoard.getState().moveTask('k3', 'c1', [...first20, 'k3']));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('k3', 'c1', { kind: 'after', value: 'm20' });
    expect(useBoard.getState().tasks.map((t) => t.id).slice(19, 22)).toEqual(['m20', 'k3', 'm21']);
    expect(drawn('Pending')).toEqual([...many.slice(0, 20).map((t) => t.title), 'Kéo thả thẻ']);
    expect(within(column('Pending')).getByLabelText('46 tasks')).toBeInTheDocument();
  });

  it('inside the column too: moved to the end of the drawn cards, it stays above the ones not drawn', async () => {
    await renderBoard();
    useBoard.setState({ sort: 'manual' });
    mockApi.boardMoveTask.mockResolvedValue(many[0]);
    await act(() => useBoard.getState().moveTask('m1', 'c1', [...first20.slice(1), 'm1']));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('m1', 'c1', { kind: 'after', value: 'm20' });
    expect(drawn('Pending')).toEqual([...many.slice(1, 20).map((t) => t.title), 'Task 1']);
  });

  it('dropped between drawn cards it lands before the next one, as usual', async () => {
    await renderBoard();
    useBoard.setState({ sort: 'manual' });
    mockApi.boardMoveTask.mockResolvedValue({ ...other, columnId: 'c1', columnName: 'Pending' });
    await act(() => useBoard.getState().moveTask('k3', 'c1', ['m1', 'k3', ...first20.slice(1)]));
    expect(mockApi.boardMoveTask).toHaveBeenCalledWith('k3', 'c1', { kind: 'before', value: 'm2' });
    expect(drawn('Pending').slice(0, 3)).toEqual(['Task 1', 'Kéo thả thẻ', 'Task 2']);
    // One more card in the column: it draws one more, so the last of the first 20 stays in sight.
    expect(drawn('Pending')).toHaveLength(21);
  });
});
