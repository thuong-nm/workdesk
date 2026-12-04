-- Workdesk sync server — protocol version 5 (docs/sync-protocol.md → Notifications): events about what someone else did
-- that concerns an account (a task assigned to its member person, its role changed, its removal from a project), read
-- with `GET /v1/notifications` and kept 30 days.
--
-- Additive only (see src/db.rs): the previous binary keeps running on this schema; it neither records nor purges
-- events, and the table simply stops growing until the newer binary is back.

-- One row per event and account. `seq` orders an account's events (clients page by it); a transaction inserts its
-- events last, under an advisory lock, so they become visible in `seq` order (src/notifications.rs). `project_id` has
-- no foreign key: an event outlives its project (a member removed from it, a project deleted since). `data` holds
-- what the event shows, as it was when recorded: `project_name`, `actor_name`, and `task_id` + `task_title`
-- (`task_assigned`) or `role` (`role_changed`).
CREATE TABLE notifications (
    seq        BIGSERIAL PRIMARY KEY,
    user_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind       TEXT NOT NULL,
    project_id UUID,
    data       JSONB NOT NULL DEFAULT '{}',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX notifications_user_id_seq_idx ON notifications (user_id, seq);
