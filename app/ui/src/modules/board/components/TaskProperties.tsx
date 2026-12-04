import { useState, type KeyboardEvent, type ReactElement, type ReactNode } from 'react';
import { api, errorMessage, type Field, type FieldValue, type Task } from '@/lib/api';
import { cn } from '@/lib/cn';
import { ROLE_MARK, asUrl } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { Button } from '@/components/ui/Button';
import { TextInput } from '@/components/ui/Field';
import { Popover } from '@/components/ui/Popover';
import { TypeBadge } from '@/components/ui/Marks';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { RoughCheckbox } from '@/components/sketch/rough';
import { fieldsOf, useBoard } from '../store';
import { useDraft } from '../hooks/useDraft';
import { KIND_ICON, optionOf, valueOf } from '../fields';
import { DateInput } from './DateInput';

interface ValueProps {
  /** Id of the control (its row label points at it). */
  id: string;
  labelId: string;
  field: Field;
  value: FieldValue | undefined;
  save: (value: FieldValue) => Promise<boolean>;
}

const blurOnEnter = (e: KeyboardEvent<HTMLInputElement>) => {
  if (e.key === 'Enter') e.currentTarget.blur();
};

/** Text and link fields: saved on blur or Enter; empty clears. A link gets an "open" button. */
function TextValue({ id, field, value, save }: ValueProps) {
  const stored = typeof value === 'string' ? value : '';
  const text = useDraft(stored);
  const url = field.kind === 'url' ? asUrl(text.draft) : null;
  return (
    <div className="flex items-center gap-2">
      <TextInput
        id={id}
        type={field.kind === 'url' ? 'url' : 'text'}
        value={text.draft}
        placeholder={S.fields.empty}
        onFocus={() => text.setFocused(true)}
        onChange={(e) => text.setDraft(e.target.value)}
        onKeyDown={blurOnEnter}
        onBlur={() => {
          text.setFocused(false);
          const v = text.draft.trim();
          if (v !== stored) void save(v || null);
        }}
      />
      {url && (
        <Button
          variant="quiet"
          aria-label={S.fields.openLink}
          title={url.href}
          onClick={() => api.openUrl(url.href).catch((e) => toast({ title: S.common.openLinkFailed, description: errorMessage(e), variant: 'error' }))}
        >
          <Icon name="external" />
        </Button>
      )}
    </div>
  );
}

/** Number: saved on blur or Enter; empty clears; something that is not a number goes back to the saved value. */
function NumberValue({ id, value, save }: ValueProps) {
  const stored = typeof value === 'number' ? String(value) : '';
  const num = useDraft(stored);
  return (
    <TextInput
      id={id}
      type="number"
      inputMode="decimal"
      step="any"
      value={num.draft}
      placeholder={S.fields.empty}
      onFocus={() => num.setFocused(true)}
      onChange={(e) => num.setDraft(e.target.value)}
      onKeyDown={blurOnEnter}
      onBlur={(e) => {
        num.setFocused(false);
        const raw = num.draft.trim();
        if (e.currentTarget.validity.badInput) return num.setDraft(stored);
        if (raw === stored) return;
        if (!raw) return void save(null);
        const n = Number(raw);
        if (!Number.isFinite(n)) return num.setDraft(stored);
        void save(n).then((ok) => {
          if (!ok) num.setDraft(stored);
        });
      }}
    />
  );
}

function CheckboxValue({ id, value, save }: ValueProps) {
  const checked = value === true;
  return (
    <button id={id} type="button" role="checkbox" aria-checked={checked} className="btn-quiet -ml-1" onClick={() => void save(!checked)}>
      <RoughCheckbox checked={checked} className="text-ink" />
    </button>
  );
}

/** Select: the chosen option as a chip; a popover lists the options as chips, plus Clear. */
function SelectValue({ id, field, value, save }: ValueProps) {
  const [open, setOpen] = useState(false);
  const current = optionOf(field, value);
  const choose = (v: FieldValue) => {
    setOpen(false);
    if (v !== (current?.id ?? null)) void save(v);
  };
  return (
    <div className="relative">
      <button
        id={id}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen(true)}
        className="field flex items-center gap-2 text-left"
      >
        {current ? <TypeBadge name={current.name} color={current.color} /> : <span className="text-ink-muted">{S.fields.empty}</span>}
        <Icon name="chevron" className="ml-auto size-4 shrink-0" />
      </button>
      {open && (
        <Popover label={S.fields.choose(field.name)} onClose={() => setOpen(false)} className="left-0 top-10 w-64">
          {field.options.length === 0 ? (
            <p className="wd-text-body text-ink-muted">{S.fields.noOptions}</p>
          ) : (
            <ul className="flex flex-col gap-1">
              {field.options.map((o) => (
                <li key={o.id}>
                  <button
                    type="button"
                    aria-pressed={o.id === current?.id}
                    onClick={() => choose(o.id)}
                    className="flex w-full items-center gap-2 rounded-sketch-1 px-2 py-1 text-left hover:bg-surface-sunken"
                  >
                    <TypeBadge name={o.name} color={o.color} />
                    {o.id === current?.id && <Icon name="check" className="ml-auto size-4" />}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <Button size="sm" className="mt-3 w-full" disabled={!current} onClick={() => choose(null)}>
            {S.fields.clear}
          </Button>
        </Popover>
      )}
    </div>
  );
}

/** Multi-select: every option as a chip; a chosen one wears its highlighter, the others are pencilled in. */
function MultiValue({ labelId, field, value, save }: ValueProps) {
  const chosen = new Set(Array.isArray(value) ? value : []);
  if (field.options.length === 0) return <p className="wd-text-body py-1h text-ink-muted">{S.fields.noOptions}</p>;
  return (
    <div role="group" aria-labelledby={labelId} className="flex flex-wrap gap-1h py-1">
      {field.options.map((o) => {
        const on = chosen.has(o.id);
        return (
          <button
            key={o.id}
            type="button"
            aria-pressed={on}
            onClick={() => {
              const next = field.options.filter((x) => (x.id === o.id ? !on : chosen.has(x.id))).map((x) => x.id);
              void save(next.length ? next : null);
            }}
            className={cn(
              'wd-text-badge rounded-swash border-thin px-1h py-half',
              on ? cn('border-ink text-on-highlight', ROLE_MARK[o.color]) : 'border-dashed border-ink-muted text-ink-muted hover:text-ink',
            )}
          >
            {o.name}
          </button>
        );
      })}
    </div>
  );
}

function DateValue({ id, value, save }: ValueProps) {
  return <DateInput id={id} value={typeof value === 'string' ? value : null} onSave={(v) => save(v || null)} />;
}

const EDITORS: Record<Field['kind'], (p: ValueProps) => ReactElement> = {
  text: TextValue,
  url: TextValue,
  number: NumberValue,
  checkbox: CheckboxValue,
  select: SelectValue,
  multi_select: MultiValue,
  date: DateValue,
};

/** One property of the task panel, Notion-like: icon + name on the left, the value on the right. */
export function PropertyRow({ icon, label, htmlFor, labelId, children }: {
  icon: IconName;
  label: string;
  /** The control the label names (none for a group, e.g. a multi-select: it points at `labelId` instead). */
  htmlFor?: string;
  labelId?: string;
  children: ReactNode;
}) {
  return (
    <div className="prop-row flex items-start gap-3">
      <label id={labelId} htmlFor={htmlFor} className="prop-row-label flex min-h-control-sm w-32 shrink-0 items-center gap-2 text-ink-muted">
        <Icon name={icon} className="size-4 shrink-0" />
        <span className="wd-text-body truncate" title={label}>
          {label}
        </span>
      </label>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

/**
 * The task's custom fields (its own board's) as property rows, each saved on its own. Fields are added and changed in
 * Settings → Board → Fields.
 */
export function TaskProperties({ task }: { task: Task }) {
  const fields = useBoard((s) => fieldsOf(s, task.projectId));
  const setFieldValue = useBoard((s) => s.setFieldValue);
  if (fields.length === 0) return null;
  return (
    <section aria-label={S.fields.title} className="flex flex-col gap-1">
      {fields.map((f) => {
        const id = `task-field-${f.id}`;
        const labelId = `${id}-label`;
        const Editor = EDITORS[f.kind];
        return (
          <PropertyRow key={f.id} icon={KIND_ICON[f.kind]} label={f.name} labelId={labelId} htmlFor={f.kind === 'multi_select' ? undefined : id}>
            <Editor id={id} labelId={labelId} field={f} value={valueOf(task, f.id)} save={(v) => setFieldValue(task.id, f.id, v)} />
          </PropertyRow>
        );
      })}
    </section>
  );
}
