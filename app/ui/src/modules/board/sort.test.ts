import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Field, Task } from '@/lib/api';
import { tasks as fixtureTasks } from '@/test/fixtures';
import { DEFAULT_SORT, SORT_STORAGE_KEY, effectiveSort, fieldSort, readSortPref, sortTasks, storeSortPref } from './sort';

const task = (id: string, over: Partial<Task> = {}): Task => ({ ...fixtureTasks[1], id, title: id, sortKey: 'm', ...over });
const ids = (list: Task[]) => list.map((t) => t.id);

describe('sortTasks', () => {
  it('due date: dated tasks first, soonest first; the rest by updated time, newest first', () => {
    const list = [
      task('none-old', { updatedAt: 100 }),
      task('dec-20', { dueDate: '2026-12-20', updatedAt: 1 }),
      task('none-new', { updatedAt: 300 }),
      task('dec-05', { dueDate: '2026-12-05', updatedAt: 2 }),
      task('next-year', { dueDate: '2027-01-02', updatedAt: 999 }),
    ];
    expect(ids(sortTasks(list, 'due'))).toEqual(['dec-05', 'dec-20', 'next-year', 'none-new', 'none-old']);
  });

  it('title: A→Z, Vietnamese-aware, ignoring case and accents', () => {
    const list = [task('d1', { title: 'Đà Lạt' }), task('b', { title: 'bình minh' }), task('a2', { title: 'Ánh trăng' }), task('a1', { title: 'anh sáng' }), task('d0', { title: 'Dự án' })];
    // "anh sáng" < "Ánh trăng" (s < t once accents are ignored); Đ is its own letter after D in Vietnamese.
    expect(ids(sortTasks(list, 'title'))).toEqual(['a1', 'a2', 'b', 'd0', 'd1']);
  });

  it('priority: most urgent first, no priority last; ties as by due date', () => {
    const list = [
      task('none', { priority: null, dueDate: '2026-01-01' }),
      task('low', { priority: 'low' }),
      task('high-late', { priority: 'high', dueDate: '2026-12-20' }),
      task('urgent', { priority: 'urgent' }),
      task('high-soon', { priority: 'high', dueDate: '2026-12-05' }),
      task('medium', { priority: 'medium' }),
    ];
    expect(ids(sortTasks(list, 'priority'))).toEqual(['urgent', 'high-soon', 'high-late', 'medium', 'low', 'none']);
  });

  it('created / updated: newest first', () => {
    const list = [task('old', { createdAt: 1, updatedAt: 30 }), task('mid', { createdAt: 2, updatedAt: 10 }), task('new', { createdAt: 3, updatedAt: 20 })];
    expect(ids(sortTasks(list, 'created'))).toEqual(['new', 'mid', 'old']);
    expect(ids(sortTasks(list, 'updated'))).toEqual(['old', 'new', 'mid']);
  });

  it('ties fall back to sortKey, then id, so the order is stable', () => {
    // Same title once case and accents are ignored; same due date; same times.
    const list = [
      task('k-b', { title: 'Họp', sortKey: 'b', dueDate: '2026-12-12' }),
      task('k-z', { title: 'hop', sortKey: 'a', dueDate: '2026-12-12' }),
      task('k-a', { title: 'HỌP', sortKey: 'b', dueDate: '2026-12-12' }),
    ];
    const expected = ['k-z', 'k-a', 'k-b'];
    for (const sort of ['due', 'title', 'created', 'updated'] as const) {
      expect(ids(sortTasks(list, sort))).toEqual(expected);
      expect(ids(sortTasks([...list].reverse(), sort))).toEqual(expected);
    }
  });

  it('manual keeps the board order as it came (the drag order) and never copies', () => {
    const list = [task('b', { sortKey: 'z' }), task('a', { sortKey: 'a' })];
    expect(sortTasks(list, 'manual')).toBe(list);
    // Sorting never changes the input.
    const before = ids(list);
    sortTasks(list, 'title');
    expect(ids(list)).toEqual(before);
  });
});

describe('sort preference (localStorage)', () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => vi.restoreAllMocks());

  it('defaults to due date when missing or invalid', () => {
    expect(readSortPref()).toBe('due');
    expect(DEFAULT_SORT).toBe('due');
    localStorage.setItem(SORT_STORAGE_KEY, 'colour');
    expect(readSortPref()).toBe('due');
  });

  it('reads back what was stored', () => {
    for (const sort of ['title', 'created', 'updated', 'manual', 'due'] as const) {
      storeSortPref(sort);
      expect(localStorage.getItem(SORT_STORAGE_KEY)).toBe(sort);
      expect(readSortPref()).toBe(sort);
    }
  });

  it('survives a storage that throws (private mode, blocked site data)', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new DOMException('denied', 'SecurityError');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('full', 'QuotaExceededError');
    });
    expect(readSortPref()).toBe('due');
    expect(() => storeSortPref('title')).not.toThrow();
  });
});

describe('the board store', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('starts with the saved sort', async () => {
    localStorage.setItem(SORT_STORAGE_KEY, 'created');
    vi.resetModules();
    const { useBoard } = await import('./store');
    expect(useBoard.getState().sort).toBe('created');
  });

  it('starts with due date when storage throws', async () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new DOMException('denied', 'SecurityError');
    });
    vi.resetModules();
    const { useBoard } = await import('./store');
    expect(useBoard.getState().sort).toBe('due');
  });
});

describe('sorting by a custom field', () => {
  const base = { showOnCard: false, deleted: false, createdAt: 1, updatedAt: 1, options: [], sortKey: 'a' };
  const f = (id: string, kind: Field['kind'], over: Partial<Field> = {}): Field => ({ ...base, id, name: id, kind, ...over });
  const withV = (id: string, values: Task['values'], updatedAt = 1) => task(id, { values, updatedAt });

  it('number / date / text: values first, ascending; then the rest, newest update first', () => {
    const est = f('est', 'number');
    const list = [withV('none-old', {}, 1), withV('ten', { est: 10 }), withV('two', { est: 2 }), withV('none-new', {}, 9), withV('neg', { est: -1 })];
    expect(ids(sortTasks(list, fieldSort('est'), [est]))).toEqual(['neg', 'two', 'ten', 'none-new', 'none-old']);

    const rel = f('rel', 'date');
    const dates = [withV('jan', { rel: '2027-01-02' }), withV('dec', { rel: '2026-12-24' }), withV('none', {})];
    expect(ids(sortTasks(dates, fieldSort('rel'), [rel]))).toEqual(['dec', 'jan', 'none']);

    const cust = f('cust', 'text');
    const texts = [withV('b', { cust: 'bình' }), withV('a', { cust: 'Ánh' }), withV('blank', { cust: '' }), withV('d', { cust: 'Đức' })];
    expect(ids(sortTasks(texts, fieldSort('cust'), [cust]))).toEqual(['a', 'b', 'd', 'blank']);
  });

  it('select by option order; checkbox ticked first', () => {
    const pri = f('pri', 'select', { options: [{ id: 'hi', name: 'High', color: 'red' }, { id: 'lo', name: 'Low', color: 'green' }] });
    const list = [withV('low', { pri: 'lo' }), withV('none', {}), withV('high', { pri: 'hi' }), withV('gone-option', { pri: 'zz' })];
    expect(ids(sortTasks(list, fieldSort('pri'), [pri]))).toEqual(['high', 'low', 'gone-option', 'none']);

    const ok = f('ok', 'checkbox');
    const boxes = [withV('unticked', { ok: false }), withV('none', {}), withV('ticked', { ok: true })];
    expect(ids(sortTasks(boxes, fieldSort('ok'), [ok]))).toEqual(['ticked', 'unticked', 'none']);
  });

  it('falls back to the default when the field is gone, deleted or cannot be sorted by', () => {
    const list = [task('dated', { dueDate: '2026-12-12' }), task('plain', { values: { est: 1 } })];
    const est = f('est', 'number');
    expect(effectiveSort(fieldSort('est'), [est])).toBe(fieldSort('est'));
    expect(effectiveSort(fieldSort('est'), [])).toBe('due');
    expect(effectiveSort(fieldSort('est'), [{ ...est, deleted: true }])).toBe('due');
    expect(effectiveSort(fieldSort('tags'), [f('tags', 'multi_select')])).toBe('due');
    expect(ids(sortTasks(list, fieldSort('est'), []))).toEqual(['dated', 'plain']);
  });

  it('a field sort is stored and read back as field:<id>', () => {
    localStorage.clear();
    storeSortPref(fieldSort('est'));
    expect(localStorage.getItem(SORT_STORAGE_KEY)).toBe('field:est');
    expect(readSortPref()).toBe('field:est');
    localStorage.setItem(SORT_STORAGE_KEY, 'field:');
    expect(readSortPref()).toBe('due');
    localStorage.clear();
  });
});
