import { describe, expect, it } from 'vitest';
import type { Task } from '@/lib/api';
import { fields, tasks } from '@/test/fixtures';
import { formatDay } from '@/lib/dates';
import { cardChips, isEmptyValue } from './fields';

const withValues = (values: Task['values']): Task => ({ ...tasks[0], values });

describe('card chips', () => {
  it('shows the fields marked "show on card" that have a value, in field order', () => {
    const chips = cardChips(
      withValues({ 'f-pri': 'o-high', 'f-est': 2.5, 'f-area': ['o-rust', 'o-ui'], 'f-ok': true, 'f-rel': '2026-12-24', 'f-spec': 'https://x.dev', 'f-old': 'gone' }),
      fields,
    );
    expect(chips.map((c) => (c.kind === 'value' ? `${c.name}: ${c.value}` : c.name))).toEqual([
      'High',
      'Estimate: 2.5',
      'Giao diện', // option order, not the order stored
      'Rust',
      'Reviewed',
      `Release: ${formatDay('2026-12-24')}`,
    ]);
    expect(chips[0]).toMatchObject({ kind: 'option', color: 'red', title: 'Priority: High' });
    expect(chips[4]).toMatchObject({ kind: 'check' });
  });

  it('leaves out empty values, unticked boxes and options that no longer exist', () => {
    expect(cardChips(withValues({ 'f-pri': 'o-gone', 'f-ok': false, 'f-area': [], 'f-est': 0 }), fields).map((c) => c.key)).toEqual(['f-est']);
    expect(cardChips({ ...tasks[0], values: undefined as unknown as Task['values'] }, fields)).toEqual([]);
  });

  it('an empty value is null, "", [] or missing; false and 0 are values', () => {
    expect([null, undefined, '', []].every(isEmptyValue)).toBe(true);
    expect([false, 0, 'x', ['a']].some(isEmptyValue)).toBe(false);
  });
});
