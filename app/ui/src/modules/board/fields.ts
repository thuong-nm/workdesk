// Custom task fields (like Notion properties): what counts as a value, how a value reads on a card. Pure.
import type { Field, FieldKind, FieldOption, FieldValue, Task } from '@/lib/api';
import type { IconName } from '@/components/sketch/Icon';
import { asUrl } from '@/lib/sketch';
import { formatDay } from '@/lib/dates';

/** The icon in front of a field's name (settings, the task panel). */
export const KIND_ICON: Record<FieldKind, IconName> = {
  text: 'text',
  number: 'number',
  select: 'select',
  multi_select: 'tags',
  date: 'calendar',
  checkbox: 'checkbox',
  url: 'link',
};

/** Kinds the board can sort by (multi-select has no single value to order by). */
export const SORTABLE_KINDS: readonly FieldKind[] = ['number', 'date', 'text', 'url', 'select', 'checkbox'];
export const hasOptions = (kind: FieldKind) => kind === 'select' || kind === 'multi_select';

/** A task's value for a field (`values` may be missing from a core that predates custom fields). */
export const valueOf = (task: Task, fieldId: string): FieldValue | undefined => task.values?.[fieldId];

/** No value: missing, null, "" or an empty list. (An unticked checkbox, `false`, is a value.) */
export function isEmptyValue(value: FieldValue | undefined): boolean {
  return value === null || value === undefined || value === '' || (Array.isArray(value) && value.length === 0);
}

export const optionOf = (field: Field, id: FieldValue | undefined): FieldOption | null =>
  typeof id === 'string' ? (field.options.find((o) => o.id === id) ?? null) : null;

/** The chosen options of a multi-select, in the field's option order (unknown ids dropped). */
export const optionsOf = (field: Field, ids: FieldValue | undefined): FieldOption[] =>
  Array.isArray(ids) ? field.options.filter((o) => ids.includes(o.id)) : [];

const numbers = new Intl.NumberFormat(undefined, { maximumFractionDigits: 6 });

/** A chip on a card. */
export type CardChip =
  | { kind: 'option'; key: string; name: string; color: FieldOption['color']; title: string }
  | { kind: 'check'; key: string; name: string; title: string }
  | { kind: 'value'; key: string; name: string; value: string; title: string };

/**
 * What a card shows for the fields marked "Show on card" that have a value, in field order: option chips for
 * select / multi-select, "✓ Name" for a ticked checkbox, "Name: value" for the rest (dates like the due date).
 */
export function cardChips(task: Task, fields: Field[]): CardChip[] {
  const out: CardChip[] = [];
  for (const f of fields) {
    if (!f.showOnCard || f.deleted) continue;
    const v = valueOf(task, f.id);
    if (isEmptyValue(v)) continue;
    switch (f.kind) {
      case 'select': {
        const o = optionOf(f, v);
        if (o) out.push({ kind: 'option', key: `${f.id}:${o.id}`, name: o.name, color: o.color, title: `${f.name}: ${o.name}` });
        break;
      }
      case 'multi_select':
        for (const o of optionsOf(f, v)) out.push({ kind: 'option', key: `${f.id}:${o.id}`, name: o.name, color: o.color, title: `${f.name}: ${o.name}` });
        break;
      case 'checkbox':
        if (v === true) out.push({ kind: 'check', key: f.id, name: f.name, title: f.name });
        break;
      case 'date':
        if (typeof v === 'string') out.push({ kind: 'value', key: f.id, name: f.name, value: formatDay(v), title: `${f.name}: ${v}` });
        break;
      case 'number':
        if (typeof v === 'number') out.push({ kind: 'value', key: f.id, name: f.name, value: numbers.format(v), title: `${f.name}: ${v}` });
        break;
      case 'url': {
        if (typeof v !== 'string') break;
        const url = asUrl(v);
        const shown = url ? url.hostname.replace(/^www\./, '') + (url.pathname.length > 1 ? url.pathname : '') : v;
        out.push({ kind: 'value', key: f.id, name: f.name, value: shown, title: `${f.name}: ${v}` });
        break;
      }
      default:
        if (typeof v === 'string') out.push({ kind: 'value', key: f.id, name: f.name, value: v, title: `${f.name}: ${v}` });
    }
  }
  return out;
}
