import { describe, expect, it } from 'vitest';
import { columnDragId, columnDropPosition, dropPosition, moveAcross, moveWithin, resolveTaskDrop } from './dnd';

describe('dropPosition', () => {
  it('lands before the visible card that follows the dropped one', () => {
    expect(dropPosition(['a', 'x', 'b', 'c'], 'x')).toEqual({ kind: 'before', value: 'b' });
    expect(dropPosition(['x', 'a'], 'x')).toEqual({ kind: 'before', value: 'a' });
  });
  it('lands at the bottom when dropped last (or alone)', () => {
    expect(dropPosition(['a', 'b', 'x'], 'x')).toEqual({ kind: 'bottom' });
    expect(dropPosition(['x'], 'x')).toEqual({ kind: 'bottom' });
  });
});

describe('columnDropPosition', () => {
  it('uses before the next column, else after the previous one', () => {
    expect(columnDropPosition(['c2', 'c1', 'c3'], 'c2')).toEqual({ kind: 'before', value: 'c1' });
    expect(columnDropPosition(['c1', 'c3', 'c2'], 'c2')).toEqual({ kind: 'after', value: 'c3' });
  });
});

describe('drag across and within columns', () => {
  const start = { c1: ['a', 'b', 'c'], c2: ['d', 'e'], c3: [] };

  it('moves a card into another column at the hovered card, or below it', () => {
    expect(moveAcross(start, 'b', 'e')).toEqual({ c1: ['a', 'c'], c2: ['d', 'b', 'e'], c3: [] });
    expect(moveAcross(start, 'b', 'e', true)).toEqual({ c1: ['a', 'c'], c2: ['d', 'e', 'b'], c3: [] });
  });

  it('appends when hovering the column itself (e.g. an empty column)', () => {
    expect(moveAcross(start, 'a', columnDragId('c3'))).toEqual({ c1: ['b', 'c'], c2: ['d', 'e'], c3: ['a'] });
  });

  it('reorders within a column', () => {
    expect(moveWithin(start, 'a', 'c')).toEqual({ c1: ['b', 'c', 'a'], c2: ['d', 'e'], c3: [] });
    expect(moveWithin(start, 'c', 'a')).toEqual({ c1: ['c', 'a', 'b'], c2: ['d', 'e'], c3: [] });
  });

  it('resolves the final drop into a column + position (before / bottom), or null for no move', () => {
    const across = moveAcross(start, 'b', 'e');
    expect(resolveTaskDrop(start, across, 'b')).toEqual({ taskId: 'b', columnId: 'c2', orderedIds: ['d', 'b', 'e'], position: { kind: 'before', value: 'e' } });
    const toEnd = moveWithin(start, 'a', 'c');
    expect(resolveTaskDrop(start, toEnd, 'a')?.position).toEqual({ kind: 'bottom' });
    const empty = moveAcross(start, 'a', columnDragId('c3'));
    expect(resolveTaskDrop(start, empty, 'a')).toMatchObject({ columnId: 'c3', position: { kind: 'bottom' } });
    expect(resolveTaskDrop(start, start, 'a')).toBeNull();
  });

  it('positions relative to VISIBLE cards when a filter hides some', () => {
    // Column c1 really holds a, h1, b, h2, c — the filter hides h1 / h2. Dropping x between a and b
    // must send "before b", which the core resolves against the full list.
    const visible = { c1: ['a', 'b', 'c'], c2: ['x'] };
    const after = moveAcross(visible, 'x', 'b');
    expect(resolveTaskDrop(visible, after, 'x')?.position).toEqual({ kind: 'before', value: 'b' });
  });
});
