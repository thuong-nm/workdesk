import { useState, type FormEvent } from 'react';
import { S } from '@/lib/strings';
import { Dialog } from '@/components/ui/Dialog';
import { Button } from '@/components/ui/Button';
import { FieldRow, Select, TextInput } from '@/components/ui/Field';
import { defaultColumnId, useBoard } from '../store';

/** Quick create ("+" on a column, or the C key): title required; default column Pending; new task goes on top. */
export function QuickCreateDialog({ columnId, onClose }: { columnId: string | null; onClose: () => void }) {
  const columns = useBoard((s) => s.columns);
  const types = useBoard((s) => s.types);
  const createTask = useBoard((s) => s.createTask);
  const [title, setTitle] = useState('');
  const [column, setColumn] = useState(columnId ?? defaultColumnId(columns) ?? '');
  const [taskType, setTaskType] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const t = title.trim();
    if (!t) {
      setError(S.task.titleRequired);
      return;
    }
    setBusy(true);
    const task = await createTask({
      title: t,
      ...(column ? { column } : {}),
      ...(taskType ? { taskType } : {}),
      position: { kind: 'top' },
    });
    setBusy(false);
    if (task) onClose();
  };

  return (
    <Dialog title={S.task.createTitle} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
        <FieldRow label={S.task.title} htmlFor="new-task-title" error={error}>
          <TextInput
            id="new-task-title"
            data-autofocus
            strong
            value={title}
            placeholder={S.task.titlePlaceholder}
            aria-required="true"
            aria-invalid={!!error}
            onChange={(e) => {
              setTitle(e.target.value);
              if (error) setError(null);
            }}
          />
        </FieldRow>
        <div className="grid grid-cols-2 gap-4">
          <FieldRow label={S.task.column} htmlFor="new-task-column">
            <Select id="new-task-column" value={column} onChange={(e) => setColumn(e.target.value)}>
              {columns.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </Select>
          </FieldRow>
          <FieldRow label={S.task.type} htmlFor="new-task-type">
            <Select id="new-task-type" value={taskType} onChange={(e) => setTaskType(e.target.value)}>
              <option value="">{S.task.noType}</option>
              {types.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </Select>
          </FieldRow>
        </div>
        <div className="mt-1 flex justify-end gap-3">
          <Button onClick={onClose}>{S.common.cancel}</Button>
          <Button type="submit" variant="primary" disabled={busy}>
            {S.task.create}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
