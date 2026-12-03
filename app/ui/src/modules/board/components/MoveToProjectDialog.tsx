import { useState, type FormEvent } from 'react';
import type { Task } from '@/lib/api';
import { S } from '@/lib/strings';
import { boardName, useProjects } from '@/stores/projects';
import { Dialog } from '@/components/ui/Dialog';
import { Button } from '@/components/ui/Button';
import { FieldRow, Select } from '@/components/ui/Field';
import { useBoard } from '../store';

/** "Move to project…" (task panel): pick another board; a copy goes there and the original to its board's trash. */
export function MoveToProjectDialog({ task, onClose }: { task: Task; onClose: () => void }) {
  const targets = useProjects((s) => s.projects).filter((p) => p.id !== task.projectId);
  const moveTaskToProject = useBoard((s) => s.moveTaskToProject);
  const [target, setTarget] = useState(targets[0]?.id ?? '');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!target || busy) return;
    setBusy(true);
    const problem = await moveTaskToProject(task, target);
    setBusy(false);
    // Moved: the task left this board, so the panel closes and this dialog with it.
    if (problem) setError(problem);
    else onClose();
  };

  return (
    <Dialog title={S.projects.moveTitle} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
        <p className="wd-text-card-title text-ink">{task.title}</p>
        <FieldRow label={S.projects.moveTarget} htmlFor="move-task-target" hint={S.projects.moveDetail}>
          <Select id="move-task-target" data-autofocus value={target} onChange={(e) => setTarget(e.target.value)}>
            {targets.map((p) => (
              <option key={p.id} value={p.id}>
                {boardName(p)}
              </option>
            ))}
          </Select>
        </FieldRow>
        {error && (
          <p role="alert" className="wd-text-body text-danger">
            {error}
          </p>
        )}
        <div className="mt-1 flex justify-end gap-3">
          <Button onClick={onClose}>{S.common.cancel}</Button>
          <Button type="submit" variant="primary" disabled={busy || !target}>
            {S.projects.move}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
