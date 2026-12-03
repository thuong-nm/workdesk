// Projects (shared boards) and the invitations to this account (docs/ipc.md → Projects). App-level, like the account
// store: the board follows `currentProject` (modules/board/store.ts subscribes), and anything that shows invitations
// reads them here. `workdesk://projects-changed` arrives through `apply` (App.tsx).
import { create } from 'zustand';
import { api, toApiError, type Invitation, type MemberRole, type Project, type ProjectChanges, type ProjectsState } from '@/lib/api';
import { S } from '@/lib/strings';
import { useAccount } from './account';
import { useApp } from './app';
import { useLocale } from './locale';
import { toast } from './toasts';

type Status = 'idle' | 'loading' | 'ready' | 'error';

interface ProjectsStore {
  status: Status;
  error: string | null;
  /** The personal board first, then the projects (oldest first). Exactly one is `current`. */
  projects: Project[];
  /** Invitations to this account, as of the last sync. */
  invitations: Invitation[];
  /** Invitations accepted here whose project has not arrived yet (it comes with the next sync). `open`: joined from a
   * link, so the board opens when it arrives. */
  joining: { id: string; name: string; open?: boolean }[];
  /** Join / Decline running for these project ids. */
  answering: string[];
  /** Projects deleted or left here, until a sync shows them gone (their own toast already said so). */
  leaving: string[];

  load: () => Promise<void>;
  /** `workdesk://projects-changed`: the projects and invitations now. Says so when the current project is gone. */
  apply: (state: ProjectsState) => void;
  /** Another database is now active: forget everything, load again. */
  resetForProfile: () => Promise<void>;
  /** Makes a board current (the board reloads). Resolves false when it could not (shown as a toast). */
  switchTo: (id: string) => Promise<boolean>;

  // The rest resolve with the error to show (the command's own sentence, D3), or null when done.
  /** Creates the project and opens it. `code` is required; `icon` as in `Project.icon` ("" = none). */
  create: (name: string, code: string, icon?: string) => Promise<string | null>;
  rename: (id: string, name: string) => Promise<string | null>;
  /** Changes the name, code and/or icon (owner only). */
  update: (id: string, changes: ProjectChanges) => Promise<string | null>;
  /** `error`: the sentence to show, or null when invited; `emailed`: the server emailed them a link. */
  invite: (id: string, email: string, role: MemberRole) => Promise<{ error: string | null; emailed: boolean }>;
  /** Owner only: makes a member a manager or a developer. */
  setRole: (id: string, userId: string, role: MemberRole) => Promise<string | null>;
  cancelInvite: (id: string, email: string) => Promise<string | null>;
  removeMember: (id: string, userId: string) => Promise<string | null>;
  /** Deletes the project for everyone (owner); this computer goes back to the personal board. */
  remove: (id: string) => Promise<string | null>;
  /** Leaves the project (editor); this computer goes back to the personal board. */
  leave: (id: string) => Promise<string | null>;

  /** Accepts an invitation; the project arrives with the next sync, and a toast then offers to open it. */
  join: (invitation: Invitation) => Promise<boolean>;
  decline: (invitation: Invitation) => Promise<boolean>;

  /**
   * A `workdesk://project/<id>` link (the invitation email's button): shows the board, joining the project first when
   * this account is invited (the button was the yes). Signed out, it waits for the sign-in.
   */
  openFromLink: (id: string) => Promise<void>;
}

/** A link that arrived signed out: opened after the sign-in (`resetForProfile`). */
let linkAfterSignIn: string | null = null;

/** The board the `board_*` commands work on (null until loaded). */
export const currentProject = (s: { projects: Project[] }): Project | null => s.projects.find((p) => p.current) ?? null;

/**
 * Whether this account is a developer on the board `id`: it sees and changes only the tasks assigned to it, and can't
 * delete tasks, move them to another project or change the board (Rust refuses those anyway, saying who can).
 */
export const isDeveloper = (s: { projects: Project[] }, id: string | undefined): boolean =>
  !!id && s.projects.find((p) => p.id === id)?.role === 'developer';

/** How a board is called in the UI: the personal board's stored name is not translated. */
export const boardName = (p: Project): string => (p.personal ? S.projects.personal : p.name);

/** The sentence to show for a projects command's error: its own message (D3), or plainly "needs a connection". */
export function projectErrorMessage(e: unknown): string {
  const err = toApiError(e);
  return err.code === 'offline' ? S.projects.offline : err.message;
}

const failed = (title: string, e: unknown) => toast({ title, description: projectErrorMessage(e), variant: 'error' });

/** Bumped when the active database changes: answers to requests made before are dropped. */
let epoch = 0;

export const useProjects = create<ProjectsStore>((set, get) => {
  const replace = (p: Project) =>
    set((s) => ({
      projects: s.projects.some((x) => x.id === p.id)
        ? s.projects.map((x) => (x.id === p.id ? p : p.current ? { ...x, current: false } : x))
        : [...s.projects.map((x) => (p.current ? { ...x, current: false } : x)), p],
    }));
  const patch = (id: string, change: (p: Project) => Project) =>
    set((s) => ({ projects: s.projects.map((p) => (p.id === id ? change(p) : p)) }));
  const nameOf = (id: string) => {
    const p = get().projects.find((x) => x.id === id);
    return p ? boardName(p) : '';
  };

  /** After a delete or leave the server accepted: back to the personal board, and the project off the list at once. */
  const dropProject = async (id: string) => {
    const personal = get().projects.find((p) => p.personal);
    if (currentProject(get())?.id === id && personal) await get().switchTo(personal.id);
    set((s) => ({ projects: s.projects.filter((p) => p.id !== id) }));
  };

  const answer = async (invitation: Invitation, run: () => Promise<unknown>, title: string) => {
    const id = invitation.projectId;
    if (get().answering.includes(id)) return false;
    set((s) => ({ answering: [...s.answering, id] }));
    try {
      await run();
      set((s) => ({ invitations: s.invitations.filter((i) => i.projectId !== id) }));
      return true;
    } catch (e) {
      failed(title, e);
      return false;
    } finally {
      set((s) => ({ answering: s.answering.filter((x) => x !== id) }));
    }
  };

  return {
    status: 'idle',
    error: null,
    projects: [],
    invitations: [],
    joining: [],
    answering: [],
    leaving: [],

    load: async () => {
      const ep = epoch;
      if (get().status !== 'ready') set({ status: 'loading', error: null });
      try {
        // Invitations are secondary: the boards still show when they can't be read.
        const [projects, invitations] = await Promise.all([api.projectsList(), api.projectsInvitations().catch(() => null)]);
        if (ep !== epoch) return;
        set({ projects, status: 'ready', error: null, ...(invitations ? { invitations } : {}) });
      } catch (e) {
        if (ep === epoch && get().status !== 'ready') set({ status: 'error', error: projectErrorMessage(e) });
      }
    },

    apply: ({ projects, invitations }) => {
      const before = currentProject(get());
      const after = projects.find((p) => p.current) ?? null;
      const { joining, leaving } = get();
      const arrived = joining.filter((j) => projects.some((p) => p.id === j.id));
      const here = (id: string) => projects.some((p) => p.id === id);
      set({
        projects,
        invitations,
        status: 'ready',
        error: null,
        joining: joining.filter((j) => !arrived.includes(j)),
        leaving: leaving.filter(here),
      });
      // The current project is gone (deleted, left, removed): Rust shows the personal board again.
      if (before && after && before.id !== after.id && !here(before.id) && !leaving.includes(before.id)) {
        toast({ title: S.projects.gone(boardName(before)), description: S.projects.goneDetail });
      }
      for (const j of arrived) {
        if (after?.id === j.id) continue;
        if (j.open) {
          void get().switchTo(j.id);
          continue;
        }
        const p = projects.find((x) => x.id === j.id);
        toast({ title: S.projects.arrived(p?.name ?? j.name), action: { label: S.projects.open, onClick: () => void get().switchTo(j.id) } });
      }
    },

    resetForProfile: async () => {
      epoch++;
      set(useProjects.getInitialState(), true);
      await get().load();
      const link = linkAfterSignIn;
      if (link && useAccount.getState().status?.profile === 'account') {
        linkAfterSignIn = null;
        await get().openFromLink(link);
      }
    },

    switchTo: async (id) => {
      if (currentProject(get())?.id === id) return true;
      const ep = epoch;
      try {
        const p = await api.projectsSetCurrent(id);
        if (ep === epoch) replace({ ...p, current: true });
        return true;
      } catch (e) {
        failed(S.projects.switchFailed, e);
        return false;
      }
    },

    create: async (name, code, icon) => {
      try {
        const p = await (icon ? api.projectsCreate(name, code, icon) : api.projectsCreate(name, code));
        replace({ ...p, current: false });
        await get().switchTo(p.id);
        return null;
      } catch (e) {
        return projectErrorMessage(e);
      }
    },

    rename: async (id, name) => {
      try {
        // Which board is current is this device's business: keep it as it is here.
        const p = await api.projectsRename(id, name);
        replace({ ...p, current: currentProject(get())?.id === p.id });
        return null;
      } catch (e) {
        return projectErrorMessage(e);
      }
    },

    update: async (id, changes) => {
      try {
        const p = await api.projectsUpdate(id, changes);
        replace({ ...p, current: currentProject(get())?.id === p.id });
        return null;
      } catch (e) {
        return projectErrorMessage(e);
      }
    },

    // Membership changes are server calls; the local state follows with the next sync (`apply`). Until then the
    // dialog shows what the server already accepted.
    invite: async (id, email, role) => {
      try {
        const { emailed, ...invite } = await api.projectsInvite(id, email, role, useLocale.getState().locale);
        const key = invite.email.toLowerCase();
        patch(id, (p) => ({ ...p, invites: [...p.invites.filter((i) => i.email.toLowerCase() !== key), invite] }));
        return { error: null, emailed };
      } catch (e) {
        return { error: projectErrorMessage(e), emailed: false };
      }
    },

    setRole: async (id, userId, role) => {
      try {
        await api.projectsSetMemberRole(id, userId, role);
        patch(id, (p) => ({ ...p, members: p.members.map((m) => (m.userId === userId ? { ...m, role } : m)) }));
        return null;
      } catch (e) {
        return projectErrorMessage(e);
      }
    },

    cancelInvite: async (id, email) => {
      try {
        await api.projectsCancelInvite(id, email);
        patch(id, (p) => ({ ...p, invites: p.invites.filter((i) => i.email !== email) }));
        return null;
      } catch (e) {
        return projectErrorMessage(e);
      }
    },

    removeMember: async (id, userId) => {
      try {
        await api.projectsRemoveMember(id, userId);
        patch(id, (p) => ({ ...p, members: p.members.filter((m) => m.userId !== userId) }));
        return null;
      } catch (e) {
        return projectErrorMessage(e);
      }
    },

    remove: async (id) => {
      const name = nameOf(id);
      set((s) => ({ leaving: [...s.leaving, id] }));
      try {
        await api.projectsDelete(id);
      } catch (e) {
        set((s) => ({ leaving: s.leaving.filter((x) => x !== id) }));
        return projectErrorMessage(e);
      }
      await dropProject(id);
      toast({ title: S.projects.deleted(name) });
      return null;
    },

    leave: async (id) => {
      const name = nameOf(id);
      set((s) => ({ leaving: [...s.leaving, id] }));
      try {
        await api.projectsLeave(id);
      } catch (e) {
        set((s) => ({ leaving: s.leaving.filter((x) => x !== id) }));
        return projectErrorMessage(e);
      }
      await dropProject(id);
      toast({ title: S.projects.left(name) });
      return null;
    },

    join: async (invitation) => {
      const ok = await answer(invitation, () => api.projectsJoin(invitation.projectId), S.projects.joinFailed);
      if (!ok) return false;
      const { projectId: id, projectName: name } = invitation;
      if (get().projects.some((p) => p.id === id)) {
        // Already here (the sync was quicker than the answer).
        toast({ title: S.projects.joined(name), action: { label: S.projects.open, onClick: () => void get().switchTo(id) } });
      } else {
        set((s) => ({ joining: [...s.joining.filter((j) => j.id !== id), { id, name }] }));
        toast({ title: S.projects.joined(name), description: S.projects.joinedDetail });
      }
      return true;
    },

    decline: async (invitation) => {
      const ok = await answer(invitation, () => api.projectsDecline(invitation.projectId), S.projects.declineFailed);
      if (ok) toast({ title: S.projects.declined(invitation.projectName) });
      return ok;
    },

    openFromLink: async (id) => {
      if (get().status !== 'ready') await get().load();
      useApp.getState().setView({ kind: 'module', id: 'board' });
      if (get().projects.some((p) => p.id === id)) {
        await get().switchTo(id);
        return;
      }
      const account = useAccount.getState().status;
      if (account?.profile !== 'account') {
        linkAfterSignIn = id;
        toast({
          title: S.projects.linkSignIn,
          description: S.projects.linkSignInDetail,
          action: { label: S.projects.signIn, onClick: () => useApp.getState().setView({ kind: 'settings', section: 'account' }) },
        });
        return;
      }
      const invitation = get().invitations.find((i) => i.projectId === id);
      try {
        await api.projectsJoin(id);
      } catch (e) {
        const err = toApiError(e);
        const email = account.user?.email;
        const description = err.code === 'not_found' && email ? S.projects.linkNotInvited(email) : projectErrorMessage(e);
        toast({ title: S.projects.linkFailed, description, variant: 'error' });
        return;
      }
      const name = invitation?.projectName ?? '';
      set((s) => ({
        invitations: s.invitations.filter((i) => i.projectId !== id),
        joining: [...s.joining.filter((j) => j.id !== id), { id, name, open: true }],
      }));
      toast({ title: S.projects.linkJoining(name || '…'), description: S.projects.linkJoiningDetail });
    },
  };
});
