import { useState } from 'react';
import type { Column } from '@/lib/api';
import { S } from '@/lib/strings';
import { Dialog } from '@/components/ui/Dialog';
import { Button } from '@/components/ui/Button';
import { FieldRow, Select } from '@/components/ui/Field';
import { useBoard } from '../store';

/** Deleting a column with tasks asks where the tasks go (board_delete_column with moveTasksTo). */
export function DeleteColumnDialog({ column, onClose }: { column: Column; onClose: () => void }) {
  const columns = useBoard((s) => s.columns);
  const deleteColumn = useBoard((s) => s.deleteColumn);
  const others = columns.filter((c) => c.id !== column.id);
  const [count, setCount] = useState(column.taskCount);
  const [target, setTarget] = useState(others[0]?.id ?? '');
  const [busy, setBusy] = useState(false);
  const needsTarget = count > 0;

  const confirm = async () => {
    setBusy(true);
    const ok = await deleteColumn(column.id, needsTarget ? target : undefined);
    setBusy(false);
    if (ok) onClose();
    // The column filled up meanwhile (e.g. the MCP server added a task): ask for a target now.
    else setCount((n) => Math.max(1, n));
  };

  return (
    <Dialog
      title={S.column.deleteTitle(column.name)}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{S.common.cancel}</Button>
          <Button variant="danger" disabled={busy || (needsTarget && !target)} onClick={() => void confirm()}>
            {S.column.deleteConfirm}
          </Button>
        </>
      }
    >
      {!needsTarget ? (
        <p className="wd-text-body text-ink">{S.column.deleteEmpty}</p>
      ) : others.length === 0 ? (
        <p className="wd-text-body text-danger">{S.column.noOtherColumn}</p>
      ) : (
        <FieldRow label={S.column.deleteMove(count)} htmlFor="delete-col-target">
          <Select id="delete-col-target" value={target} onChange={(e) => setTarget(e.target.value)} data-autofocus>
            {others.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </Select>
        </FieldRow>
      )}
    </Dialog>
  );
}
