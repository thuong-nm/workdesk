import { useRef } from 'react';
import { S } from '@/lib/strings';
import { Icon } from '@/components/sketch/Icon';
import { NotificationPanel } from './NotificationPanel';
import { useNotificationFeedNow, useNotifications } from './store';

/** The sidebar's bell: how many things are new (capped at "9+"), and the notifications panel. */
export function NotificationBell() {
  const anchor = useRef<HTMLDivElement>(null);
  const { feed, now } = useNotificationFeedNow();
  const open = useNotifications((s) => s.open);
  const openPanel = useNotifications((s) => s.openPanel);
  const closePanel = useNotifications((s) => s.closePanel);
  const unread = feed.unread.all;
  return (
    <div ref={anchor} className="relative">
      <button
        type="button"
        aria-label={S.notifications.bell(unread)}
        aria-haspopup="dialog"
        aria-expanded={open}
        title={S.notifications.title}
        onClick={(e) => {
          if (open) return closePanel();
          // WebKit does not focus a clicked button: focus it, so closing the panel gives focus back here.
          e.currentTarget.focus();
          openPanel();
        }}
        className="btn-quiet relative"
      >
        <Icon name="bell" />
        {unread > 0 && (
          <span
            aria-hidden
            className="wd-text-badge absolute -right-1 -top-1 flex min-w-5 items-center justify-center rounded-blob border-thin border-ink bg-highlight-red px-1 text-on-highlight"
          >
            {unread > 9 ? '9+' : unread}
          </span>
        )}
      </button>
      {open && <NotificationPanel feed={feed} now={now} anchor={anchor} />}
    </div>
  );
}
