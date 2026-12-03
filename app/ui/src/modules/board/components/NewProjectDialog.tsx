import { useState, type FormEvent } from 'react';
import { S } from '@/lib/strings';
import { useProjects } from '@/stores/projects';
import { Dialog } from '@/components/ui/Dialog';
import { Button } from '@/components/ui/Button';
import { FieldRow, TextInput } from '@/components/ui/Field';
import { IconPicker } from './IconPicker';

/**
 * A code suggested from a name: the first letters of its words, or the start of a one-word name, A–Z and digits only,
 * upper case ("Website relaunch" → WR, "Marketing" → MARK). Empty when the name has no Latin letter to start with.
 */
export function suggestCode(name: string): string {
  const words = name
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'D')
    .toUpperCase()
    .split(/[^A-Z0-9]+/)
    .filter(Boolean);
  const code = words.length > 1 ? words.map((w) => w[0]).join('') : (words[0] ?? '').slice(0, 4);
  const start = code.search(/[A-Z]/);
  const out = start < 0 ? '' : code.slice(start, start + 10);
  return out.length >= 2 ? out : '';
}

/** "New project…": a name, a code (suggested from the name until edited) and an icon; then it is created and opened. */
export function NewProjectDialog({ onClose }: { onClose: () => void }) {
  const create = useProjects((s) => s.create);
  const [name, setName] = useState('');
  const [code, setCode] = useState('');
  const [codeEdited, setCodeEdited] = useState(false);
  const [icon, setIcon] = useState('');
  const [nameError, setNameError] = useState<string | null>(null);
  const [codeError, setCodeError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const v = name.trim();
    const c = code.trim();
    // One thing at a time: the name first, then the code.
    setNameError(v ? null : S.projects.nameRequired);
    setCodeError(v && !c ? S.projects.codeRequired : null);
    if (!v || !c) return;
    setBusy(true);
    const problem = await create(v, c, icon);
    setBusy(false);
    if (problem) setError(problem);
    else onClose();
  };

  return (
    <Dialog title={S.projects.createTitle} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-4">
        <p className="wd-text-body text-ink-muted">{S.projects.createDetail}</p>
        <FieldRow label={S.projects.name} htmlFor="new-project-name" error={nameError}>
          <TextInput
            id="new-project-name"
            data-autofocus
            strong
            value={name}
            placeholder={S.projects.namePlaceholder}
            aria-required="true"
            aria-invalid={!!nameError}
            onChange={(e) => {
              setName(e.target.value);
              if (!codeEdited) setCode(suggestCode(e.target.value));
              setNameError(null);
              setError(null);
            }}
          />
        </FieldRow>
        <FieldRow label={S.projects.code} htmlFor="new-project-code" hint={S.projects.codeHint} error={codeError}>
          <TextInput
            id="new-project-code"
            value={code}
            maxLength={10}
            autoComplete="off"
            spellCheck={false}
            placeholder={S.projects.codePlaceholder}
            aria-required="true"
            aria-invalid={!!codeError}
            className="uppercase"
            onChange={(e) => {
              setCode(e.target.value.toUpperCase());
              setCodeEdited(true);
              setCodeError(null);
              setError(null);
            }}
          />
        </FieldRow>
        <div>
          <p className="field-label">{S.projects.icon}</p>
          <IconPicker value={icon} project={{ name: name.trim() || '?', code: code.trim() }} onChange={setIcon} />
        </div>
        {error && (
          <p role="alert" className="wd-text-body text-danger">
            {error}
          </p>
        )}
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
