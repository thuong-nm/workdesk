import type { Task } from '@/lib/api';
import { S } from '@/lib/strings';
import { Dialog } from '@/components/ui/Dialog';
import { MarkdownEditor } from '@/components/editor';
import { useBoard } from '../store';
import { useAutosave } from '../hooks/useAutosave';

/**
 * A task's source detail (DECISIONS D120): the task as its source has it (a ticket's text, an email…), in Markdown,
 * shown rendered in a wide dialog and edited in place like a note — click to edit, saved as you type and on leaving it.
 */
export function SourceDetailDialog({ task, onClose }: { task: Task; onClose: () => void }) {
  const updateTask = useBoard((s) => s.updateTask);
  const detail = useAutosave(task.sourceDetail, (sourceDetail) => void updateTask(task.id, { sourceDetail }));
  return (
    <Dialog wide title={S.task.sourceDetail} onClose={onClose}>
      {task.source && <p className="wd-text-caption -mt-2 mb-3 break-words text-ink-muted">{task.source}</p>}
      <MarkdownEditor
        id="task-source-detail"
        variant="page"
        label={S.task.sourceDetail}
        value={task.sourceDetail}
        placeholder={S.task.sourceDetailEmpty}
        hint={S.task.descriptionHint}
        onChange={detail.change}
        onSave={detail.saveNow}
        onBlur={detail.flush}
        className="-mx-4"
      />
    </Dialog>
  );
}
