import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import type { DueTask, GeneralKind, GeneralNotification, Invitation, UpdateInfo } from '@/lib/api';
import { cn } from '@/lib/cn';
import { formatDay, formatDayLong } from '@/lib/dates';
import { S } from '@/lib/strings';
import { timeAgo } from '@/lib/syncStatus';
import { useAccount } from '@/stores/account';
import { useApp } from '@/stores/app';
import { useProjects } from '@/stores/projects';
import { useUpdater } from '@/stores/updater';
import { Button } from '@/components/ui/Button';
import { Dialog, useFocusTrap } from '@/components/ui/Dialog';
import { StatusDot, TypeBadge } from '@/components/ui/Marks';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { MarkdownView } from '@/components/editor';
import { NOTIFICATION_TABS, type Feed, type NotificationTab, type SyncProblem } from './feed';
import type { ReleaseNote } from './releaseNotes';
import { generalText, useNotifications } from './store';

const TAB_LABEL: Record<NotificationTab, () => string> = {
  all: () => S.notifications.tabAll,
  general: () => S.notifications.tabGeneral,
  invitations: () => S.notifications.tabInvitations,
  updates: () => S.notifications.tabUpdates,
  due: () => S.notifications.tabDue,
};

const ROW = 'flex w-full items-start gap-2 rounded-sketch-1 px-2 py-1h text-left';
const SECTION_TITLE = 'wd-text-pencil-note px-2 pb-1 text-ink-muted';

/** "New" on a highlighter swash, before what has not been seen. */
function NewMark() {
  return <span className="wd-text-badge mr-1 inline-block rounded-swash bg-highlight-red px-1 text-on-highlight">{S.notifications.new}</span>;
}

function Empty({ icon, title, detail }: { icon: IconName; title: string; detail: string }) {
  return (
    <div className="flex flex-col items-center gap-2 px-6 py-8 text-center">
      <span className="rounded-blob border-thin border-ink-faint p-2 text-ink-muted">
        <Icon name={icon} />
      </span>
      <p className="wd-text-section-title text-ink">{title}</p>
      <p className="wd-text-body text-ink-muted">{detail}</p>
    </div>
  );
}

function Section({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="border-t-thin border-dashed border-ink-faint py-2 first:border-t-0">
      {title && <h3 className={SECTION_TITLE}>{title}</h3>}
      <ul className="flex flex-col gap-half">{children}</ul>
    </section>
  );
}

// ---- Sync ------------------------------------------------------------------------------------------------------

function SyncRow({ problem, isNew, now }: { problem: SyncProblem; isNew: boolean; now: number }) {
  const sync = useAccount((s) => s.sync);
  const setView = useApp((s) => s.setView);
  const closePanel = useNotifications((s) => s.closePanel);
  const text = {
    signedOut: [S.notifications.signedOutTitle, S.notifications.signedOutDetail],
    outdated: [S.notifications.outdatedTitle, S.notifications.outdatedDetail],
    failing: [
      S.notifications.failingTitle,
      S.notifications.failingDetail(sync?.lastError ?? S.sync.errorFallback, sync?.lastSyncAt ? timeAgo(sync.lastSyncAt, now) : null),
    ],
  }[problem.kind];
  return (
    <li>
      <button
        type="button"
        className={cn(ROW, 'hover:bg-surface-sunken')}
        onClick={() => {
          closePanel();
          setView({ kind: 'settings', section: 'account' });
        }}
      >
        <StatusDot color="red" className="mt-1h" />
        <span className="min-w-0 flex-1">
          <span className="wd-text-body-strong block text-danger">
            {isNew && <NewMark />}
            {text[0]}
          </span>
          <span className="wd-text-caption block text-ink-muted">{text[1]}</span>
          <span className="wd-text-caption mt-half block text-ink underline">{S.notifications.openAccount}</span>
        </span>
      </button>
    </li>
  );
}

// ---- General ---------------------------------------------------------------------------------------------------

const GENERAL_ICON: Record<GeneralKind, IconName> = { taskAssigned: 'checkbox', roleChanged: 'people', removedFromProject: 'people' };

/**
 * Someone assigned you a task (opens it while it is on a board here), changed your role (opens the project while it
 * is still here) or removed you from a project (nothing to open).
 */
function GeneralRow({ item, isNew, now }: { item: GeneralNotification; isNew: boolean; now: number }) {
  const openTask = useNotifications((s) => s.openTask);
  const openProject = useNotifications((s) => s.openProject);
  const projectHere = useProjects((s) => s.projects.some((p) => p.id === item.projectId));
  let open: (() => void) | null = null;
  if (item.kind === 'taskAssigned' && item.taskAvailable) open = () => void openTask(item.projectId, item.taskId);
  else if (item.kind === 'roleChanged' && projectHere) open = () => void openProject(item.projectId);
  const when = timeAgo(item.createdAt, now);
  const content = (
    <>
      <Icon name={GENERAL_ICON[item.kind]} className="mt-half size-4 shrink-0 text-ink-muted" />
      <span className="min-w-0 flex-1">
        <span className="wd-text-body block break-words text-ink">
          {isNew && <NewMark />}
          {generalText(item)}
        </span>
        <span className="wd-text-caption block text-ink-muted">{item.kind === 'taskAssigned' ? `${item.projectName} · ${when}` : when}</span>
      </span>
    </>
  );
  return (
    <li>
      {open ? (
        <button type="button" className={cn(ROW, 'hover:bg-surface-sunken')} onClick={open}>
          {content}
        </button>
      ) : (
        <div className={ROW}>{content}</div>
      )}
    </li>
  );
}

function GeneralError() {
  const error = useNotifications((s) => (s.generalStatus === 'error' ? s.generalError : null));
  if (!error) return null;
  return (
    <p role="alert" className="wd-text-caption px-2 py-2 text-danger">
      {S.notifications.generalLoadFailed} {error}
    </p>
  );
}

// ---- Invitations -----------------------------------------------------------------------------------------------

function InvitationRow({ invitation, isNew, now, onDecline }: { invitation: Invitation; isNew: boolean; now: number; onDecline: (i: Invitation) => void }) {
  const busy = useProjects((s) => s.answering.includes(invitation.projectId));
  const join = useProjects((s) => s.join);
  const markRead = useNotifications((s) => s.markInvitationRead);
  const textId = useId();
  const who = invitation.invitedByName || invitation.invitedByEmail;
  return (
    <li className={ROW}>
      <Icon name="mail" className="mt-half size-4 shrink-0" />
      <div className="min-w-0 flex-1">
        <p id={textId} className="wd-text-body text-ink">
          {isNew && <NewMark />}
          {S.projects.invitedYou(who, invitation.projectName)}
        </p>
        <p className="wd-text-caption text-ink-muted">
          {`${timeAgo(invitation.invitedAt, now)} · ${S.projects.invitedAs(S.projects.roles[invitation.role])}`}
        </p>
        <div className="mt-1h flex gap-2">
          <Button
            size="sm"
            aria-describedby={textId}
            disabled={busy}
            onClick={() => {
              markRead(invitation);
              void join(invitation);
            }}
          >
            {S.projects.join}
          </Button>
          <Button size="sm" aria-describedby={textId} disabled={busy} onClick={() => onDecline(invitation)}>
            {S.projects.decline}
          </Button>
        </div>
      </div>
    </li>
  );
}

/** Accepted here; the project comes with the next sync (then a toast offers to open it, see stores/projects.ts). */
function JoiningRow({ name }: { name: string }) {
  return (
    <li className={ROW}>
      <Icon name="people" className="mt-half size-4 shrink-0 text-ink-muted" />
      <div className="min-w-0 flex-1">
        <p className="wd-text-body text-ink">{S.notifications.joining(name)}</p>
        <p className="wd-text-caption text-ink-muted">{S.projects.joinedDetail}</p>
      </div>
    </li>
  );
}

// ---- Due -------------------------------------------------------------------------------------------------------

function DueRow({ task, isNew }: { task: DueTask; isNew: boolean }) {
  const open = useNotifications((s) => s.openTask);
  return (
    <li>
      <button type="button" className={cn(ROW, 'hover:bg-surface-sunken')} onClick={() => void open(task.projectId, task.id)}>
        <Icon name="calendar" className={cn('mt-half size-4 shrink-0', task.when === 'overdue' ? 'text-danger' : 'text-ink-muted')} />
        <span className="min-w-0 flex-1">
          <span className="wd-text-body-strong block truncate text-ink">
            {isNew && <NewMark />}
            {task.title}
          </span>
          <span className="wd-text-caption mt-half flex flex-wrap items-center gap-x-2 gap-y-1 text-ink-muted">
            {!task.personal && <span className="max-w-40 truncate">{task.projectName}</span>}
            <TypeBadge name={task.columnName} color={task.columnColor} className="max-w-32" />
            <span className={cn(task.when === 'overdue' && 'text-danger')} title={formatDayLong(task.dueDate)}>
              {formatDay(task.dueDate)}
            </span>
          </span>
        </span>
      </button>
    </li>
  );
}

const DUE_GROUPS: { when: DueTask['when']; title: () => string }[] = [
  { when: 'overdue', title: () => S.notifications.overdue },
  { when: 'today', title: () => S.notifications.today },
  { when: 'upcoming', title: () => S.notifications.tomorrow },
];

function DueSections({ feed }: { feed: Feed }) {
  return (
    <>
      {DUE_GROUPS.map(({ when, title }) => {
        const tasks = feed.due.filter((t) => t.when === when);
        if (tasks.length === 0) return null;
        return (
          <Section key={when} title={title()}>
            {tasks.map((t) => (
              <DueRow key={`${t.projectId}:${t.id}`} task={t} isNew={feed.isNewDue(t)} />
            ))}
          </Section>
        );
      })}
    </>
  );
}

function DueError() {
  const error = useNotifications((s) => (s.dueStatus === 'error' ? s.dueError : null));
  if (!error) return null;
  return (
    <p role="alert" className="wd-text-caption px-2 py-2 text-danger">
      {S.notifications.dueLoadFailed} {error}
    </p>
  );
}

// ---- Updates ---------------------------------------------------------------------------------------------------

function UpdateReadyRow({ update, isNew }: { update: UpdateInfo; isNew: boolean }) {
  const installing = useUpdater((s) => s.phase === 'installing');
  const install = useUpdater((s) => s.install);
  return (
    <li className={ROW}>
      <Icon name="update" className="mt-half size-4 shrink-0" />
      <div className="min-w-0 flex-1">
        <p className="wd-text-body-strong text-ink">
          {isNew && <NewMark />}
          {S.notifications.updateReady(update.version)}
        </p>
        <p className="wd-text-caption text-ink-muted">{S.notifications.updateReadyDetail}</p>
        <Button size="sm" variant="primary" className="mt-1h" disabled={installing} onClick={() => void install()}>
          {installing ? S.update.restarting : S.update.restartNow}
        </Button>
      </div>
    </li>
  );
}

/** A version's notes, about five lines until "Show more"; unread ones start open. */
function ReleaseNoteRow({ note, isNew }: { note: ReleaseNote; isNew: boolean }) {
  const [expanded, setExpanded] = useState(isNew);
  const [fits, setFits] = useState(false);
  const body = useRef<HTMLDivElement>(null);
  const bodyId = useId();
  useLayoutEffect(() => {
    const el = body.current;
    // Short notes need no toggle (unmeasured, e.g. in tests: keep it).
    if (el && !expanded) setFits(el.scrollHeight > 0 && el.scrollHeight <= el.clientHeight + 1);
  }, [expanded, note.body]);
  return (
    <li className="px-2 py-1h">
      <h4 className="wd-text-label text-ink">
        {isNew && <NewMark />}
        {S.notifications.version(note.version)}
      </h4>
      <div ref={body} id={bodyId} className={cn('release-note mt-1', !expanded && 'release-note-clamped')}>
        <MarkdownView source={note.body} />
      </div>
      {!(fits && !expanded) && (
        <button
          type="button"
          aria-expanded={expanded}
          aria-controls={bodyId}
          className="wd-text-caption mt-1 text-ink underline"
          onClick={() => setExpanded((v) => !v)}
        >
          {expanded ? S.notifications.showLess : S.notifications.showMore}
        </button>
      )}
    </li>
  );
}

// ---- The panel -------------------------------------------------------------------------------------------------

function TabButton({ tab, active, count, unread, panelId, onPick }: {
  tab: NotificationTab;
  active: boolean;
  count: number;
  unread: number;
  panelId: string;
  onPick: () => void;
}) {
  return (
    <button
      type="button"
      role="tab"
      id={`${panelId}-${tab}`}
      aria-selected={active}
      aria-controls={panelId}
      // The panel opens with focus on the shown tab (arrow keys then move between the tabs).
      data-autofocus={active || undefined}
      aria-label={[TAB_LABEL[tab](), String(count), unread > 0 ? S.notifications.newInTab(unread) : ''].filter(Boolean).join(', ')}
      tabIndex={active ? 0 : -1}
      onClick={onPick}
      className={cn('wd-text-label flex items-center gap-1 px-1 py-1', active ? 'text-ink' : 'text-ink-muted hover:text-ink')}
    >
      <span className={cn('rounded-swash px-1', active && 'bg-accent text-on-highlight')}>{TAB_LABEL[tab]()}</span>
      <span className={cn('wd-text-pencil-note rounded-blob px-1', unread > 0 ? 'bg-highlight-red text-on-highlight' : 'text-ink-muted')}>{count}</span>
    </button>
  );
}

/** Left / Right / Home / End move between the tabs (WAI-ARIA tabs, activated on focus). */
function tabKeys(e: KeyboardEvent<HTMLElement>, tab: NotificationTab, setTab: (t: NotificationTab) => void) {
  const i = NOTIFICATION_TABS.indexOf(tab);
  const last = NOTIFICATION_TABS.length - 1;
  const next = { ArrowRight: i === last ? 0 : i + 1, ArrowLeft: i === 0 ? last : i - 1, Home: 0, End: last }[e.key];
  if (next === undefined) return;
  e.preventDefault();
  setTab(NOTIFICATION_TABS[next]);
  e.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]')[next]?.focus();
}

/**
 * The bell's popover: tabs All / General / Invitations / Updates / Due with their counts, "Mark all as read", and what
 * each lists. `anchor` (the bell) toggles it, so a press there is not "outside".
 */
export function NotificationPanel({ feed, now, anchor }: { feed: Feed; now: number; anchor: RefObject<HTMLElement | null> }) {
  const ref = useRef<HTMLDivElement>(null);
  const panelId = useId();
  const tab = useNotifications((s) => s.tab);
  const setTab = useNotifications((s) => s.setTab);
  const closePanel = useNotifications((s) => s.closePanel);
  const markAllRead = useNotifications((s) => s.markAllRead);
  const markRead = useNotifications((s) => s.markInvitationRead);
  const dueStatus = useNotifications((s) => s.dueStatus);
  const generalStatus = useNotifications((s) => s.generalStatus);
  const joining = useProjects((s) => s.joining);
  const decline = useProjects((s) => s.decline);
  const [declining, setDeclining] = useState<Invitation | null>(null);

  useFocusTrap(ref, closePanel);
  // A press outside closes the panel — except while the decline question is open (its dialog sits outside the panel).
  const asking = declining !== null;
  useEffect(() => {
    if (asking) return;
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (ref.current?.contains(target) || anchor.current?.contains(target)) return;
      if (target instanceof Element && target.closest('[data-layer]')) return;
      closePanel();
    };
    document.addEventListener('mousedown', onDown);
    return () => document.removeEventListener('mousedown', onDown);
  }, [closePanel, anchor, asking]);

  const invitations = (
    <>
      {feed.invitations.map((i) => (
        <InvitationRow key={i.projectId} invitation={i} isNew={feed.isNewInvitation(i)} now={now} onDecline={setDeclining} />
      ))}
      {joining.map((j) => (
        <JoiningRow key={j.id} name={j.name} />
      ))}
    </>
  );
  const hasInvitations = feed.invitations.length + joining.length > 0;
  const syncRow = feed.sync && <SyncRow problem={feed.sync} isNew={feed.syncNew} now={now} />;
  const updateRow = feed.update && <UpdateReadyRow update={feed.update} isNew={feed.updateNew} />;
  const newNoteKeys = new Set(feed.newNotes.map((n) => n.version));
  const dueEmpty = feed.due.length === 0;
  const generalRows = (items: GeneralNotification[]) =>
    items.map((n) => <GeneralRow key={n.id} item={n} isNew={feed.isNewGeneral(n)} now={now} />);

  let body: ReactNode;
  if (tab === 'all') {
    const nothing = !feed.sync && feed.newGeneral.length === 0 && !hasInvitations && dueEmpty && !feed.update && feed.newNotes.length === 0;
    body = nothing ? (
      <>
        <DueError />
        <Empty icon="bell" title={S.notifications.emptyAllTitle} detail={S.notifications.emptyAllDetail} />
      </>
    ) : (
      <>
        {syncRow && <Section title={S.notifications.sync}>{syncRow}</Section>}
        {feed.newGeneral.length > 0 && <Section title={S.notifications.tabGeneral}>{generalRows(feed.newGeneral)}</Section>}
        {hasInvitations && <Section title={S.notifications.tabInvitations}>{invitations}</Section>}
        <DueError />
        {!dueEmpty && <DueSections feed={feed} />}
        {(feed.update || feed.newNotes.length > 0) && (
          <Section title={S.notifications.tabUpdates}>
            {updateRow}
            {feed.newNotes.map((n) => (
              <ReleaseNoteRow key={n.version} note={n} isNew />
            ))}
          </Section>
        )}
      </>
    );
  } else if (tab === 'general') {
    body = (
      <>
        <GeneralError />
        {feed.general.length === 0 ? (
          generalStatus !== 'error' && <Empty icon="people" title={S.notifications.emptyGeneralTitle} detail={S.notifications.emptyGeneralDetail} />
        ) : (
          <Section>{generalRows(feed.general)}</Section>
        )}
      </>
    );
  } else if (tab === 'invitations') {
    body = hasInvitations ? (
      <Section>{invitations}</Section>
    ) : (
      <Empty icon="mail" title={S.notifications.emptyInvitationsTitle} detail={S.notifications.emptyInvitationsDetail} />
    );
  } else if (tab === 'updates') {
    body =
      feed.update || feed.notes.length > 0 ? (
        <Section>
          {updateRow}
          {feed.notes.map((n) => (
            <ReleaseNoteRow key={n.version} note={n} isNew={newNoteKeys.has(n.version)} />
          ))}
        </Section>
      ) : (
        <Empty icon="update" title={S.notifications.emptyUpdatesTitle} detail={S.notifications.emptyUpdatesDetail} />
      );
  } else {
    body = (
      <>
        <DueError />
        {dueEmpty ? (
          dueStatus !== 'error' && <Empty icon="calendar" title={S.notifications.emptyDueTitle} detail={S.notifications.emptyDueDetail} />
        ) : (
          <DueSections feed={feed} />
        )}
      </>
    );
  }

  return (
    <div
      ref={ref}
      role="dialog"
      aria-label={S.notifications.title}
      className="notification-panel sketchy shadow-float absolute left-0 top-full z-40 mt-2 flex flex-col rounded-sketch-3 bg-surface text-ink"
    >
      <div className="flex items-center justify-between gap-3 px-3 pt-3">
        <h2 className="wd-text-section-title">{S.notifications.title}</h2>
        <Button variant="quiet" className="wd-text-label px-2" disabled={feed.unread.all === 0} onClick={markAllRead}>
          <Icon name="check" className="size-4" />
          {S.notifications.markAllRead}
        </Button>
      </div>
      <div
        role="tablist"
        aria-label={S.notifications.tabs}
        className="flex flex-wrap items-center gap-x-1 border-b-thin border-dashed border-ink-faint px-2 pb-2 pt-1"
        onKeyDown={(e) => tabKeys(e, tab, setTab)}
      >
        {NOTIFICATION_TABS.map((t) => (
          <TabButton key={t} tab={t} active={tab === t} count={feed.counts[t]} unread={feed.unread[t]} panelId={panelId} onPick={() => setTab(t)} />
        ))}
      </div>
      <div id={panelId} role="tabpanel" aria-labelledby={`${panelId}-${tab}`} className="min-h-0 flex-1 overflow-y-auto px-1 pb-2">
        {body}
      </div>
      {declining && (
        <Dialog
          title={S.notifications.declineTitle(declining.projectName)}
          onClose={() => setDeclining(null)}
          footer={
            <>
              <Button onClick={() => setDeclining(null)}>{S.common.cancel}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  markRead(declining);
                  void decline(declining);
                  setDeclining(null);
                }}
              >
                {S.projects.decline}
              </Button>
            </>
          }
        >
          <p className="wd-text-body text-ink">{S.notifications.declineDetail(declining.invitedByName || declining.invitedByEmail)}</p>
        </Dialog>
      )}
    </div>
  );
}
