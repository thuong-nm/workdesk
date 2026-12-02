import { useEffect, useState } from 'react';
import type { TaskType } from '@/lib/api';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { TextInput } from '@/components/ui/Field';
import { Icon } from '@/components/sketch/Icon';
import { StatusDot } from '@/components/ui/Marks';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { useBoard } from '../store';
import { ColorPicker } from './ColorPicker';

function TypeRow({ type, onDelete }: { type: TaskType; onDelete: () => void }) {
  const updateType = useBoard((s) => s.updateType);
  const [name, setName] = useState(type.name);
  const [picking, setPicking] = useState(false);
  const [base, setBase] = useState(type.name);
  if (base !== type.name) {
    setBase(type.name);
    setName(type.name);
  }
  return (
    <li className="flex flex-col gap-2 py-2">
      <div className="flex items-center gap-3">
        <button
          type="button"
          className="btn-quiet"
          aria-label={S.settings.typeColor(type.name)}
          aria-expanded={picking}
          onClick={() => setPicking((v) => !v)}
        >
          <StatusDot color={type.color} className="size-4" />
        </button>
        <TextInput
          aria-label={S.settings.renameType(type.name)}
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
          onBlur={() => {
            const v = name.trim();
            if (v && v !== type.name) void updateType(type.id, { name: v });
            else setName(type.name);
          }}
        />
        <Button variant="quiet" aria-label={S.settings.deleteType(type.name)} onClick={onDelete}>
          <Icon name="trash" className="text-danger" />
        </Button>
      </div>
      {picking && (
        <div className="pl-10">
          <ColorPicker
            label={S.settings.typeColor(type.name)}
            value={type.color}
            onChange={(color) => {
              void updateType(type.id, { color });
              setPicking(false);
            }}
          />
        </div>
      )}
    </li>
  );
}

function DeleteTypeDialog({ type, onClose }: { type: TaskType; onClose: () => void }) {
  const countTasksWithType = useBoard((s) => s.countTasksWithType);
  const deleteType = useBoard((s) => s.deleteType);
  const [count, setCount] = useState<number | null>(null);
  useEffect(() => {
    let live = true;
    countTasksWithType(type.id).then(
      (n) => live && setCount(n),
      () => live && setCount(-1),
    );
    return () => {
      live = false;
    };
  }, [type.id, countTasksWithType]);
  return (
    <Dialog
      title={S.settings.deleteTypeTitle(type.name)}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{S.common.cancel}</Button>
          <Button
            variant="danger"
            disabled={count === null}
            onClick={() => {
              void deleteType(type.id);
              onClose();
            }}
          >
            {S.common.delete}
          </Button>
        </>
      }
    >
      <p className="wd-text-body text-ink">{count === null ? S.common.loading : count < 0 ? '' : S.settings.deleteTypeDetail(count)}</p>
    </Dialog>
  );
}

/** Settings → Types: add, rename, recolour, delete (warns how many tasks lose the type). */
export function TypesSettings() {
  const types = useBoard((s) => s.types);
  const status = useBoard((s) => s.status);
  const error = useBoard((s) => s.error);
  const load = useBoard((s) => s.load);
  const createType = useBoard((s) => s.createType);
  const [name, setName] = useState('');
  const [deleting, setDeleting] = useState<TaskType | null>(null);

  useEffect(() => {
    if (useBoard.getState().status === 'idle') void load();
  }, [load]);

  if (status === 'idle' || status === 'loading') return <LoadingState className="py-4" />;
  if (status === 'error') return <ErrorState title={S.board.errorTitle} error={error} onRetry={() => void load()} className="py-4" />;

  const add = () => {
    const v = name.trim();
    if (!v) return;
    void createType(v);
    setName('');
  };

  return (
    <div>
      <p className="wd-text-body mb-3 text-ink-muted">{S.settings.typesDetail}</p>
      {types.length === 0 ? (
        <StateMessage picture="notebook" title={S.settings.noTypesTitle} detail={S.settings.noTypesDetail} className="py-4" />
      ) : (
        <ul aria-label={S.settings.types}>
          {types.map((t) => (
            <TypeRow key={t.id} type={t} onDelete={() => setDeleting(t)} />
          ))}
        </ul>
      )}
      <form
        className="mt-3 flex items-end gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          add();
        }}
      >
        <TextInput aria-label={S.settings.newType} placeholder={S.settings.newType} value={name} onChange={(e) => setName(e.target.value)} />
        <Button type="submit" disabled={!name.trim()}>
          <Icon name="plus" className="size-4" />
          {S.settings.addType}
        </Button>
      </form>
      {deleting && <DeleteTypeDialog type={deleting} onClose={() => setDeleting(null)} />}
    </div>
  );
}
