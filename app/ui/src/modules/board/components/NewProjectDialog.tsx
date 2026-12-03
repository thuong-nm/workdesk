import { useState, type FormEvent } from 'react';
import { S } from '@/lib/strings';
import { useProjects } from '@/stores/projects';
import { Dialog } from '@/components/ui/Dialog';
import { Button } from '@/components/ui/Button';
import { FieldRow, TextInput } from '@/components/ui/Field';

/** "New project…": a name, then the project is created (offline too) and opened. */
export function NewProjectDialog({ onClose }: { onClose: () => void }) {
  const create = useProjects((s) => s.create);
  const [name, setName] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const v = name.trim();
    if (!v) {
      setError(S.projects.nameRequired);
      return;
    }
    setBusy(true);
    const problem = await create(v);
    setBusy(false);
    if (problem) setError(problem);
    else onClose();
  };

  return (
    <Dialog title={S.projects.createTitle} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
        <p className="wd-text-body text-ink-muted">{S.projects.createDetail}</p>
        <FieldRow label={S.projects.name} htmlFor="new-project-name" error={error}>
          <TextInput
            id="new-project-name"
            data-autofocus
            strong
            value={name}
            placeholder={S.projects.namePlaceholder}
            aria-required="true"
            aria-invalid={!!error}
            onChange={(e) => {
              setName(e.target.value);
              if (error) setError(null);
            }}
          />
        </FieldRow>
        <div className="mt-1 flex justify-end gap-3">
          <Button onClick={onClose}>{S.common.cancel}</Button>
          <Button type="submit" variant="primary" disabled={busy}>
            {busy ? S.projects.creating : S.projects.create}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
