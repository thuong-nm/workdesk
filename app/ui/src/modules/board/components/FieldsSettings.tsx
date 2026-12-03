import { useEffect, useState } from 'react';
import { FIELD_KINDS, type Color, type Field, type FieldKind, type FieldOption } from '@/lib/api';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { FieldRow, Select, TextInput } from '@/components/ui/Field';
import { StatusDot } from '@/components/ui/Marks';
import { Switch } from '@/components/ui/Switch';
import { Icon } from '@/components/sketch/Icon';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { useBoard } from '../store';
import { KIND_ICON, hasOptions } from '../fields';
import { ColorPicker } from './ColorPicker';

/** Colours handed to new options in turn (palette roles). */
const OPTION_COLORS: Color[] = ['blue', 'green', 'yellow', 'pink', 'orange', 'red', 'pencil'];

type OptionDraft = { id?: string; name: string; color: Color };
const toDrafts = (options: FieldOption[]): OptionDraft[] => options.map(({ id, name, color }) => ({ id, name, color }));

/** A name input that renames on blur or Enter (empty or unchanged puts the name back). */
function NameInput({ value, label, onRename }: { value: string; label: string; onRename: (name: string) => void }) {
  const [name, setName] = useState(value);
  const [base, setBase] = useState(value);
  if (base !== value) {
    setBase(value);
    setName(value);
  }
  return (
    <TextInput
      aria-label={label}
      value={name}
      onChange={(e) => setName(e.target.value)}
      onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
      onBlur={() => {
        const v = name.trim();
        if (v && v !== value) onRename(v);
        else setName(value);
      }}
    />
  );
}

/** Options of a select / multi-select: rename, recolour, remove, add. Every change saves the full list. */
function OptionsEditor({ field }: { field: Field }) {
  const updateField = useBoard((s) => s.updateField);
  const [picking, setPicking] = useState<string | null>(null);
  const [name, setName] = useState('');
  const drafts = toDrafts(field.options);
  const saveOptions = (options: OptionDraft[]) => updateField(field.id, { options });

  const add = () => {
    const v = name.trim();
    if (!v) return;
    const color = OPTION_COLORS[field.options.length % OPTION_COLORS.length];
    void saveOptions([...drafts, { name: v, color }]).then((ok) => ok && setName(''));
  };

  return (
    <div className="ml-10 flex flex-col gap-2 border-l-thin border-dashed border-ink-faint pl-4" role="group" aria-label={S.fields.optionsOf(field.name)}>
      {field.options.length === 0 && <p className="wd-text-body text-ink-muted">{S.fields.noOptions}</p>}
      {field.options.length > 0 && (
        <ul className="flex flex-col gap-1">
          {field.options.map((o, i) => (
            <li key={o.id} className="flex flex-col gap-2">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  className="btn-quiet"
                  aria-label={S.fields.optionColor(o.name)}
                  aria-expanded={picking === o.id}
                  onClick={() => setPicking((p) => (p === o.id ? null : o.id))}
                >
                  <StatusDot color={o.color} className="size-4" />
                </button>
                <NameInput
                  value={o.name}
                  label={S.fields.renameOption(o.name)}
                  onRename={(v) => void saveOptions(drafts.map((d, j) => (j === i ? { ...d, name: v } : d)))}
                />
                <Button variant="quiet" aria-label={S.fields.removeOption(o.name)} onClick={() => void saveOptions(drafts.filter((_, j) => j !== i))}>
                  <Icon name="close" className="size-4" />
                </Button>
              </div>
              {picking === o.id && (
                <div className="pl-10">
                  <ColorPicker
                    label={S.fields.optionColor(o.name)}
                    value={o.color}
                    onChange={(color) => {
                      setPicking(null);
                      void saveOptions(drafts.map((d, j) => (j === i ? { ...d, color } : d)));
                    }}
                  />
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
      <form
        className="flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          add();
        }}
      >
        <TextInput aria-label={S.fields.newOption} placeholder={S.fields.newOption} value={name} onChange={(e) => setName(e.target.value)} />
        <Button type="submit" size="sm" disabled={!name.trim()}>
          <Icon name="plus" className="size-4" />
          {S.fields.addOption}
        </Button>
      </form>
    </div>
  );
}

function FieldRowItem({ field, first, last, onMove, onDelete }: {
  field: Field;
  first: boolean;
  last: boolean;
  onMove: (step: -1 | 1) => void;
  onDelete: () => void;
}) {
  const updateField = useBoard((s) => s.updateField);
  const [open, setOpen] = useState(false);
  const withOptions = hasOptions(field.kind);
  return (
    <li className="flex flex-col gap-2 py-2">
      <div className="flex items-center gap-2">
        <span className="flex w-8 shrink-0 justify-center text-ink" title={S.fields.kinds[field.kind]}>
          <Icon name={KIND_ICON[field.kind]} className="size-5" />
          <span className="sr-only">{S.fields.kinds[field.kind]}</span>
        </span>
        <NameInput value={field.name} label={S.fields.rename(field.name)} onRename={(name) => void updateField(field.id, { name })} />
        <span className="wd-text-pencil-note hidden w-24 shrink-0 text-ink-muted wide:inline">{S.fields.kinds[field.kind]}</span>
        {/* Same width on every row, so the names line up. */}
        <span className="flex w-24 shrink-0 justify-end">
          {withOptions && (
            <Button variant="quiet" className="wd-text-label px-2" aria-expanded={open} aria-label={S.fields.optionsOf(field.name)} onClick={() => setOpen((v) => !v)}>
              {S.fields.options}
              <Icon name={open ? 'chevronUp' : 'chevron'} className="size-4" />
            </Button>
          )}
        </span>
        <span className="flex shrink-0 items-center gap-2" title={S.fields.showOnCard}>
          <span className="wd-text-pencil-note hidden text-ink-muted xl:inline" aria-hidden>
            {S.fields.showOnCard}
          </span>
          <Switch checked={field.showOnCard} label={S.fields.showOnCardOf(field.name)} onChange={(showOnCard) => void updateField(field.id, { showOnCard })} />
        </span>
        <Button variant="quiet" aria-label={S.fields.moveUp(field.name)} disabled={first} onClick={() => onMove(-1)}>
          <Icon name="chevronUp" className="size-4" />
        </Button>
        <Button variant="quiet" aria-label={S.fields.moveDown(field.name)} disabled={last} onClick={() => onMove(1)}>
          <Icon name="chevron" className="size-4" />
        </Button>
        <Button variant="quiet" aria-label={S.fields.delete(field.name)} onClick={onDelete}>
          <Icon name="trash" className="text-danger" />
        </Button>
      </div>
      {withOptions && open && <OptionsEditor field={field} />}
    </li>
  );
}

function DeleteFieldDialog({ field, onClose }: { field: Field; onClose: () => void }) {
  const deleteField = useBoard((s) => s.deleteField);
  return (
    <Dialog
      title={S.fields.deleteTitle(field.name)}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{S.common.cancel}</Button>
          <Button
            variant="danger"
            onClick={() => {
              void deleteField(field.id);
              onClose();
            }}
          >
            {S.common.delete}
          </Button>
        </>
      }
    >
      <p className="wd-text-body text-ink">{S.fields.deleteDetail}</p>
    </Dialog>
  );
}

/**
 * Settings → Board → Fields: the board's custom task fields. Add (name + kind), rename, reorder, edit the options of
 * a select, choose which show on cards, delete (values kept) and restore.
 */
export function FieldsSettings() {
  const fields = useBoard((s) => s.fields);
  const deletedFields = useBoard((s) => s.deletedFields);
  const fieldsError = useBoard((s) => s.fieldsError);
  const status = useBoard((s) => s.status);
  const error = useBoard((s) => s.error);
  const load = useBoard((s) => s.load);
  const loadFields = useBoard((s) => s.loadFields);
  const createField = useBoard((s) => s.createField);
  const moveField = useBoard((s) => s.moveField);
  const restoreField = useBoard((s) => s.restoreField);
  const [name, setName] = useState('');
  const [kind, setKind] = useState<FieldKind>('text');
  const [addError, setAddError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState<Field | null>(null);

  useEffect(() => {
    if (useBoard.getState().status === 'idle') void load();
  }, [load]);

  if (status === 'idle' || status === 'loading') return <LoadingState className="py-4" />;
  if (status === 'error') return <ErrorState title={S.board.errorTitle} error={error} onRetry={() => void load()} className="py-4" />;
  if (fieldsError && fields.length === 0 && deletedFields.length === 0) {
    return <ErrorState title={S.fields.loadFailed} error={fieldsError} onRetry={() => void loadFields()} className="py-4" />;
  }

  const add = async () => {
    const v = name.trim();
    if (!v || busy) return;
    setBusy(true);
    const problem = await createField({ name: v, kind });
    setBusy(false);
    setAddError(problem);
    if (!problem) setName('');
  };
  const move = (field: Field, step: -1 | 1) => {
    const ids = fields.map((f) => f.id);
    const from = ids.indexOf(field.id);
    const to = from + step;
    if (to < 0 || to >= ids.length) return;
    ids.splice(from, 1);
    ids.splice(to, 0, field.id);
    void moveField(field.id, ids);
  };

  return (
    <div>
      <p className="wd-text-body mb-3 text-ink-muted">{S.fields.detail}</p>
      {fields.length === 0 ? (
        <StateMessage picture="notebook" title={S.fields.noneTitle} detail={S.fields.noneDetail} className="py-4" />
      ) : (
        <ul aria-label={S.fields.list}>
          {fields.map((f, i) => (
            <FieldRowItem
              key={f.id}
              field={f}
              first={i === 0}
              last={i === fields.length - 1}
              onMove={(step) => move(f, step)}
              onDelete={() => setDeleting(f)}
            />
          ))}
        </ul>
      )}
      <form
        className="mt-3 flex flex-wrap items-end gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          void add();
        }}
      >
        <FieldRow label={S.fields.newName} htmlFor="new-field-name" className="min-w-48 flex-1" error={addError}>
          <TextInput
            id="new-field-name"
            value={name}
            onChange={(e) => {
              setName(e.target.value);
              setAddError(null);
            }}
          />
        </FieldRow>
        <FieldRow label={S.fields.kind} htmlFor="new-field-kind" className="w-40">
          <Select id="new-field-kind" value={kind} onChange={(e) => setKind(e.target.value as FieldKind)}>
            {FIELD_KINDS.map((k) => (
              <option key={k} value={k}>
                {S.fields.kinds[k]}
              </option>
            ))}
          </Select>
        </FieldRow>
        <Button type="submit" disabled={!name.trim() || busy}>
          <Icon name="plus" className="size-4" />
          {S.fields.add}
        </Button>
      </form>
      {deletedFields.length > 0 && (
        <details className="mt-5">
          <summary className="wd-text-label cursor-pointer text-ink-muted hover:text-ink">{S.fields.deletedList(deletedFields.length)}</summary>
          <ul aria-label={S.fields.deletedList(deletedFields.length)} className="mt-2 flex flex-col gap-1">
            {deletedFields.map((f) => (
              <li key={f.id} className="flex items-center gap-2 py-1">
                <span className="flex w-8 shrink-0 justify-center text-ink-muted">
                  <Icon name={KIND_ICON[f.kind]} className="size-5" />
                </span>
                <span className="wd-text-body min-w-0 flex-1 truncate text-ink-muted">{f.name}</span>
                <Button size="sm" aria-label={S.fields.restoreOf(f.name)} onClick={() => void restoreField(f.id)}>
                  <Icon name="restore" className="size-4" />
                  {S.fields.restore}
                </Button>
              </li>
            ))}
          </ul>
        </details>
      )}
      {deleting && <DeleteFieldDialog field={deleting} onClose={() => setDeleting(null)} />}
    </div>
  );
}
