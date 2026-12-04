-- Workdesk schema v9: the bell's "General" notifications (DECISIONS D111). RELEASED MIGRATIONS ARE IMMUTABLE: never
-- edit this file, add a new one instead.
--
-- What other members did that concerns this account (assigned it a task, changed its role, removed it from a
-- project), as the sync server recorded it (`GET /v1/notifications`, docs/sync-protocol.md → Notifications). Local
-- only, never synced: each device fetches the events itself and keeps its own read marks (as the bell does, D80).
-- Account databases only; the local profile's table stays empty.

CREATE TABLE notifications (
    -- The server's sequence number: also the order, and what the next fetch continues after.
    seq          INTEGER PRIMARY KEY NOT NULL,
    -- task_assigned | role_changed | removed_from_project (the wire names).
    kind         TEXT NOT NULL,
    project_id   TEXT NOT NULL DEFAULT '',
    -- As they were when the event was recorded (shown when the project or task is no longer here).
    project_name TEXT NOT NULL DEFAULT '',
    task_id      TEXT NOT NULL DEFAULT '',
    task_title   TEXT NOT NULL DEFAULT '',
    -- role_changed: the new role (owner | manager | developer).
    role         TEXT NOT NULL DEFAULT '',
    actor_name   TEXT NOT NULL DEFAULT '',
    -- Milliseconds since the Unix epoch, the server's clock.
    created_at   INTEGER NOT NULL,
    -- When the bell showed it as read; NULL = new.
    read_at      INTEGER,
    -- When it was announced (a system notification), or decided not to be; NULL = not yet.
    notified_at  INTEGER
);
CREATE INDEX notifications_created ON notifications (created_at);
