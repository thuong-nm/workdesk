import { useEffect, useState, type FormEvent, type ReactNode } from 'react';
import { MEMBER_ROLES, type MemberRole, type Project, type ProjectMember } from '@/lib/api';
import { S } from '@/lib/strings';
import { timeAgo, useNow } from '@/lib/syncStatus';
import { useAccount } from '@/stores/account';
import { useProjects } from '@/stores/projects';
import { Dialog } from '@/components/ui/Dialog';
import { Button } from '@/components/ui/Button';
import { FieldRow, Select, TextInput } from '@/components/ui/Field';
import { Avatar } from '@/components/ui/Marks';
import { Icon } from '@/components/sketch/Icon';
import { useDraft } from '../hooks/useDraft';
import { peopleOf, useBoard } from '../store';
import { IconPicker } from './IconPicker';
import { ProjectBadge } from './ProjectBadge';

type Step = { kind: 'main' } | { kind: 'remove'; member: ProjectMember } | { kind: 'delete' } | { kind: 'leave' };

const memberName = (m: ProjectMember) => m.name || m.email;

/**
 * "Settings…" of a project. The owner renames it, changes its code and icon, invites people by email as managers or
 * developers (the server emails them a link to the project), cancels invitations, changes members' roles, removes
 * members and deletes the project; a manager or developer sees what its role allows and who is in it, and can leave.
 * Each destructive step asks first, in place of the main view. Errors are the commands' own sentences.
 */
export function ShareDialog({ projectId, onClose }: { projectId: string; onClose: () => void }) {
  const project = useProjects((s) => s.projects.find((p) => p.id === projectId) ?? null);
  const [step, setStep] = useState<Step>({ kind: 'main' });

  // The project went away meanwhile (deleted, left, removed): nothing left to show.
  useEffect(() => {
    if (!project) onClose();
  }, [project, onClose]);
  if (!project) return null;

  const back = () => setStep({ kind: 'main' });
  switch (step.kind) {
    case 'remove':
      return <RemoveMemberStep project={project} member={step.member} onDone={back} />;
    case 'delete':
      return <DeleteStep project={project} onBack={back} onDone={onClose} />;
    case 'leave':
      return <LeaveStep project={project} onBack={back} onDone={onClose} />;
    default:
      return <MainStep project={project} onClose={onClose} onStep={setStep} />;
  }
}

function MainStep({ project, onClose, onStep }: { project: Project; onClose: () => void; onStep: (s: Step) => void }) {
  // Members' pictures: their people on the project's board (member person ids are the project's own, D121).
  const people = useBoard((s) => peopleOf(s, project.id));
  const avatarOf = (m: ProjectMember) => people.find((p) => p.id === m.personId)?.avatar;
  const owner = project.role === 'owner';
  const me = useAccount((s) => s.status?.user?.id ?? null);
  const cancelInvite = useProjects((s) => s.cancelInvite);
  const setRole = useProjects((s) => s.setRole);
  const [listError, setListError] = useState<string | null>(null);
  const now = useNow();
  const ownerMember = project.members.find((m) => m.role === 'owner');

  const cancel = async (email: string) => {
    setListError(await cancelInvite(project.id, email));
  };
  const changeRole = async (m: ProjectMember, role: MemberRole) => {
    setListError(await setRole(project.id, m.userId, role));
  };
  const ownerName = ownerMember ? memberName(ownerMember) : S.projects.theOwner;

  return (
    <Dialog title={S.projects.shareTitle(project.name)} onClose={onClose}>
      <div className="flex flex-col gap-5">
        {owner ? (
          <>
            <RenameField project={project} />
            <CodeField project={project} />
            <IconField project={project} />
          </>
        ) : (
          <>
            <div className="flex items-center gap-3">
              <ProjectBadge project={project} size="lg" />
              <div className="min-w-0">
                <p className="wd-text-body-strong truncate text-ink">{project.name}</p>
                {project.code && <p className="wd-text-caption text-ink-muted">{`${S.projects.code}: ${project.code}`}</p>}
              </div>
            </div>
            <p className="wd-text-body text-ink-muted">
              {project.role === 'developer' ? S.projects.developerNote(ownerName) : S.projects.managerNote(ownerName)}
            </p>
          </>
        )}

        <section aria-labelledby="share-members">
          <h3 id="share-members" className="field-label">
            {S.projects.members}
          </h3>
          <ul className="flex flex-col gap-2">
            {project.members.map((m) => (
              <li key={m.userId} className="flex items-center gap-3">
                <Avatar person={{ name: memberName(m), avatar: avatarOf(m) }} />
                <div className="min-w-0 flex-1">
                  <p className="wd-text-body-strong truncate text-ink">{m.userId === me ? S.projects.you(memberName(m)) : memberName(m)}</p>
                  {m.name && <p className="wd-text-caption truncate text-ink-muted">{m.email}</p>}
                </div>
                {owner && m.role !== 'owner' ? (
                  <Select
                    aria-label={S.projects.roleOf(memberName(m))}
                    className="w-36 shrink-0"
                    value={m.role}
                    disabled={!project.registered}
                    onChange={(e) => void changeRole(m, e.target.value as MemberRole)}
                  >
                    {MEMBER_ROLES.map((r) => (
                      <option key={r} value={r}>
                        {S.projects.roles[r]}
                      </option>
                    ))}
                  </Select>
                ) : (
                  <span className="wd-text-pencil-note shrink-0 text-ink-muted">{S.projects.roles[m.role]}</span>
                )}
                {owner &&
                  (m.role === 'owner' ? (
                    <span aria-hidden className="w-control-sm shrink-0" />
                  ) : (
                    <button type="button" className="btn-quiet" aria-label={S.projects.removeMember(memberName(m))} onClick={() => onStep({ kind: 'remove', member: m })}>
                      <Icon name="close" className="size-4" />
                    </button>
                  ))}
              </li>
            ))}
          </ul>
        </section>

        {project.invites.length > 0 && (
          <section aria-labelledby="share-invites">
            <h3 id="share-invites" className="field-label">
              {S.projects.invited}
            </h3>
            <ul className="flex flex-col gap-2">
              {project.invites.map((i) => (
                <li key={i.email} className="flex items-center gap-3">
                  <span className="inline-flex size-avatar shrink-0 items-center justify-center text-ink-muted">
                    <Icon name="mail" className="size-4" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="wd-text-body truncate text-ink">{i.email}</p>
                    <p className="wd-text-caption text-ink-muted">
                      {`${S.projects.invitedAt(timeAgo(i.invitedAt, now))} · ${S.projects.roles[i.role]}`}
                    </p>
                  </div>
                  {owner && (
                    <button type="button" className="btn-quiet" aria-label={S.projects.cancelInvite(i.email)} onClick={() => void cancel(i.email)}>
                      <Icon name="close" className="size-4" />
                    </button>
                  )}
                </li>
              ))}
            </ul>
          </section>
        )}
        {listError && (
          <p role="alert" className="wd-text-caption -mt-3 text-danger">
            {listError}
          </p>
        )}

        {owner && <InviteForm project={project} />}

        <div className="flex items-center justify-between gap-3 border-t-thin border-dashed border-ink-faint pt-4">
          {owner ? (
            <Button variant="danger" size="sm" onClick={() => onStep({ kind: 'delete' })}>
              <Icon name="trash" className="size-4" />
              {S.projects.deleteProject}
            </Button>
          ) : (
            <Button variant="danger" size="sm" onClick={() => onStep({ kind: 'leave' })}>
              {S.projects.leaveProject}
            </Button>
          )}
          <Button onClick={onClose}>{S.common.close}</Button>
        </div>
      </div>
    </Dialog>
  );
}

/** The owner renames the project in place: Enter or leaving the field saves; empty puts the name back. */
function RenameField({ project }: { project: Project }) {
  const rename = useProjects((s) => s.rename);
  const name = useDraft(project.name);
  const [error, setError] = useState<string | null>(null);
  const commit = async () => {
    name.setFocused(false);
    const v = name.draft.trim();
    if (!v || v === project.name) {
      name.setDraft(project.name);
      return;
    }
    const problem = await rename(project.id, v);
    setError(problem);
    if (problem) name.setDraft(project.name);
  };
  return (
    <FieldRow label={S.projects.projectName} htmlFor="share-project-name" error={error}>
      <TextInput
        id="share-project-name"
        strong
        value={name.draft}
        onFocus={() => name.setFocused(true)}
        onChange={(e) => {
          name.setDraft(e.target.value);
          if (error) setError(null);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') e.currentTarget.blur();
        }}
        onBlur={() => void commit()}
      />
    </FieldRow>
  );
}

/** The owner changes the code in place, like the name: Enter or leaving the field saves; empty puts it back. */
function CodeField({ project }: { project: Project }) {
  const update = useProjects((s) => s.update);
  const code = useDraft(project.code);
  const [error, setError] = useState<string | null>(null);
  const commit = async () => {
    code.setFocused(false);
    const v = code.draft.trim().toUpperCase();
    if (!v || v === project.code) {
      code.setDraft(project.code);
      return;
    }
    const problem = await update(project.id, { code: v });
    setError(problem);
    if (problem) code.setDraft(project.code);
  };
  return (
    <FieldRow label={S.projects.code} htmlFor="share-project-code" hint={project.code ? S.projects.codeHint : S.projects.noCode} error={error}>
      <TextInput
        id="share-project-code"
        value={code.draft}
        maxLength={10}
        autoComplete="off"
        spellCheck={false}
        placeholder={S.projects.codePlaceholder}
        className="uppercase"
        onFocus={() => code.setFocused(true)}
        onChange={(e) => {
          code.setDraft(e.target.value.toUpperCase());
          if (error) setError(null);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') e.currentTarget.blur();
        }}
        onBlur={() => void commit()}
      />
    </FieldRow>
  );
}

/** The owner picks the icon; each choice is saved at once. */
function IconField({ project }: { project: Project }) {
  const update = useProjects((s) => s.update);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const save = async (icon: string) => {
    setBusy(true);
    setError(await update(project.id, { icon }));
    setBusy(false);
  };
  return (
    <div>
      <p className="field-label">{S.projects.icon}</p>
      <IconPicker value={project.icon} project={project} error={error} disabled={busy} onChange={(icon) => void save(icon)} />
    </div>
  );
}

/** Invite by email. Not possible before the project reached the server (`registered: false`). */
function InviteForm({ project }: { project: Project }) {
  const invite = useProjects((s) => s.invite);
  const [email, setEmail] = useState('');
  const [role, setRole] = useState<MemberRole>('manager');
  const [error, setError] = useState<string | null>(null);
  const [sent, setSent] = useState<{ email: string; emailed: boolean } | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const v = email.trim();
    if (!v || busy) return;
    setBusy(true);
    const result = await invite(project.id, v, role);
    setBusy(false);
    setError(result.error);
    if (!result.error) {
      setSent({ email: v, emailed: result.emailed });
      setEmail('');
    }
  };

  return (
    <form onSubmit={(e) => void submit(e)} noValidate className="flex flex-col gap-2">
      <FieldRow label={S.projects.inviteLabel} htmlFor="share-invite-email" error={error}>
        <div className="flex items-end gap-3">
          <TextInput
            id="share-invite-email"
            type="email"
            autoComplete="off"
            value={email}
            disabled={!project.registered}
            placeholder={S.projects.invitePlaceholder}
            aria-invalid={!!error}
            onChange={(e) => {
              setEmail(e.target.value);
              setError(null);
              setSent(null);
            }}
          />
          <Select
            aria-label={S.projects.role}
            className="w-36 shrink-0"
            value={role}
            disabled={!project.registered}
            onChange={(e) => setRole(e.target.value as MemberRole)}
          >
            {MEMBER_ROLES.map((r) => (
              <option key={r} value={r}>
                {S.projects.roles[r]}
              </option>
            ))}
          </Select>
          <Button type="submit" size="sm" disabled={!project.registered || busy || !email.trim()}>
            {S.projects.invite}
          </Button>
        </div>
      </FieldRow>
      <p className="wd-text-caption text-ink-muted">{S.projects.roleHelp[role]}</p>
      {sent && (
        <p role="status" className="wd-text-caption text-ink">
          {sent.emailed ? S.projects.inviteSent(sent.email) : S.projects.inviteSentNoEmail(sent.email)}
        </p>
      )}
      <p className="wd-text-caption text-ink-muted">{project.registered ? S.projects.inviteNote : S.projects.notRegistered}</p>
    </form>
  );
}

/** A question in place of the main view: title, explanation, the error if it failed, Cancel + the destructive button. */
function ConfirmStep({ title, children, error, confirm, busy, disabled, onBack, onConfirm }: {
  title: string;
  children: ReactNode;
  error: string | null;
  confirm: string;
  busy: boolean;
  disabled?: boolean;
  onBack: () => void;
  onConfirm: () => void;
}) {
  return (
    <Dialog
      title={title}
      onClose={onBack}
      footer={
        <>
          <Button onClick={onBack}>{S.common.cancel}</Button>
          <Button variant="danger" disabled={busy || disabled} onClick={onConfirm}>
            {confirm}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {children}
        {error && (
          <p role="alert" className="wd-text-body text-danger">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}

/** Runs a step's command: busy while it runs; on success `onDone`, else the error stays on screen. */
function useStepAction(run: () => Promise<string | null>, onDone: () => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const go = async () => {
    setBusy(true);
    setError(null);
    const problem = await run();
    setBusy(false);
    if (problem) setError(problem);
    else onDone();
  };
  return { busy, error, go: () => void go() };
}

function RemoveMemberStep({ project, member, onDone }: { project: Project; member: ProjectMember; onDone: () => void }) {
  const removeMember = useProjects((s) => s.removeMember);
  const action = useStepAction(() => removeMember(project.id, member.userId), onDone);
  return (
    <ConfirmStep
      title={S.projects.removeTitle(memberName(member))}
      confirm={S.projects.remove}
      onBack={onDone}
      onConfirm={action.go}
      busy={action.busy}
      error={action.error}
    >
      <p className="wd-text-body text-ink">{S.projects.removeDetail(project.name)}</p>
    </ConfirmStep>
  );
}

function DeleteStep({ project, onBack, onDone }: { project: Project; onBack: () => void; onDone: () => void }) {
  const remove = useProjects((s) => s.remove);
  const [typed, setTyped] = useState('');
  const action = useStepAction(() => remove(project.id), onDone);
  const matches = typed.trim().normalize('NFC') === project.name.trim().normalize('NFC');
  return (
    <ConfirmStep
      title={S.projects.deleteTitle(project.name)}
      confirm={S.projects.deleteConfirm}
      onBack={onBack}
      onConfirm={action.go}
      busy={action.busy}
      disabled={!matches}
      error={action.error}
    >
      <p className="wd-text-body text-ink">{project.registered ? S.projects.deleteDetail : S.projects.deleteDetailUnshared}</p>
      <FieldRow label={S.projects.deleteTypeName} htmlFor="share-delete-name">
        <TextInput
          id="share-delete-name"
          data-autofocus
          autoComplete="off"
          value={typed}
          placeholder={project.name}
          onChange={(e) => setTyped(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && matches && !action.busy) action.go();
          }}
        />
      </FieldRow>
    </ConfirmStep>
  );
}

function LeaveStep({ project, onBack, onDone }: { project: Project; onBack: () => void; onDone: () => void }) {
  const leave = useProjects((s) => s.leave);
  const action = useStepAction(() => leave(project.id), onDone);
  return (
    <ConfirmStep
      title={S.projects.leaveTitle(project.name)}
      confirm={S.projects.leaveConfirm}
      onBack={onBack}
      onConfirm={action.go}
      busy={action.busy}
      error={action.error}
    >
      <p className="wd-text-body text-ink">{S.projects.leaveDetail}</p>
    </ConfirmStep>
  );
}
