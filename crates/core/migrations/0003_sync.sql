-- Workdesk schema v3: sync. RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a new one instead.
--
-- Contract: docs/sync-protocol.md ("Local schema"). Synced tables get four columns:
--   hlc       hybrid logical clock of the last change ('' = never stamped; the sync engine stamps it before a push)
--   dirty     1 = changed here and not yet accepted by the server
--   version   edit counter (informational)
--   device_id the device (database) that made the last change
-- The triggers below stamp them on every write, so every writer (the app, the MCP server, anything later) is synced
-- without code of its own. They call two SQL functions that every connection registers before migrations run:
--   wd_sync_hlc(prev)     next HLC of the process-wide clock, greater than `prev` when that is a valid HLC
--   wd_sync_suppressed()  1 while the sync engine applies remote data on this connection, else 0
-- board_task_assignees is not synced on its own: it travels inside its task, so a change to it stamps the task.

-- Per-database sync bookkeeping (device_id, cursors, flags). Local only.
CREATE TABLE sync_state (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

-- This database's device id: a random UUID (version 4), created once.
INSERT INTO sync_state (key, value)
SELECT 'device_id',
       lower(substr(h, 1, 8) || '-' || substr(h, 9, 4) || '-4' || substr(h, 14, 3) || '-' ||
             substr('89ab', 1 + (abs(random()) % 4), 1) || substr(h, 18, 3) || '-' || substr(h, 21, 12))
FROM (SELECT hex(randomblob(16)) AS h);

-- Rows deleted for good here, waiting to be pushed as purge records (data: null).
CREATE TABLE sync_purged (
    entity       TEXT NOT NULL,
    id           TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    hlc          TEXT NOT NULL,
    version      INTEGER NOT NULL,
    device_id    TEXT NOT NULL,
    PRIMARY KEY (entity, id)
);

-- Pulled records waiting to be applied (all pages are staged, then applied together in dependency order).
CREATE TABLE sync_inbox (
    server_seq INTEGER PRIMARY KEY NOT NULL,
    entity     TEXT NOT NULL,
    id         TEXT NOT NULL,
    -- The record as received (JSON).
    record     TEXT NOT NULL
);

ALTER TABLE workspaces ADD COLUMN hlc TEXT NOT NULL DEFAULT '';
ALTER TABLE workspaces ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
ALTER TABLE workspaces ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE workspaces ADD COLUMN device_id TEXT NOT NULL DEFAULT '';

ALTER TABLE people ADD COLUMN hlc TEXT NOT NULL DEFAULT '';
ALTER TABLE people ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
ALTER TABLE people ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE people ADD COLUMN device_id TEXT NOT NULL DEFAULT '';

ALTER TABLE board_columns ADD COLUMN hlc TEXT NOT NULL DEFAULT '';
ALTER TABLE board_columns ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
ALTER TABLE board_columns ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE board_columns ADD COLUMN device_id TEXT NOT NULL DEFAULT '';

ALTER TABLE board_task_types ADD COLUMN hlc TEXT NOT NULL DEFAULT '';
ALTER TABLE board_task_types ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
ALTER TABLE board_task_types ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE board_task_types ADD COLUMN device_id TEXT NOT NULL DEFAULT '';

ALTER TABLE board_tasks ADD COLUMN hlc TEXT NOT NULL DEFAULT '';
ALTER TABLE board_tasks ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
ALTER TABLE board_tasks ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE board_tasks ADD COLUMN device_id TEXT NOT NULL DEFAULT '';

CREATE TRIGGER wd_sync_workspaces_ai AFTER INSERT ON workspaces
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE workspaces SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'workspaces' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_workspaces_au AFTER UPDATE ON workspaces
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE workspaces SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_workspaces_ad AFTER DELETE ON workspaces
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('workspaces', OLD.id, OLD.id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

CREATE TRIGGER wd_sync_people_ai AFTER INSERT ON people
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE people SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'people' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_people_au AFTER UPDATE ON people
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE people SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_people_ad AFTER DELETE ON people
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('people', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

CREATE TRIGGER wd_sync_board_columns_ai AFTER INSERT ON board_columns
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_columns SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'board_columns' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_columns_au AFTER UPDATE ON board_columns
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_columns SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_columns_ad AFTER DELETE ON board_columns
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('board_columns', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

CREATE TRIGGER wd_sync_board_task_types_ai AFTER INSERT ON board_task_types
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_task_types SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'board_task_types' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_task_types_au AFTER UPDATE ON board_task_types
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_task_types SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_task_types_ad AFTER DELETE ON board_task_types
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('board_task_types', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

CREATE TRIGGER wd_sync_board_tasks_ai AFTER INSERT ON board_tasks
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'board_tasks' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_tasks_au AFTER UPDATE ON board_tasks
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_tasks_ad AFTER DELETE ON board_tasks
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('board_tasks', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

-- Assignees travel inside their task: any change stamps the task.
CREATE TRIGGER wd_sync_board_task_assignees_ai AFTER INSERT ON board_task_assignees
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = version + 1
    WHERE id = NEW.task_id;
END;

CREATE TRIGGER wd_sync_board_task_assignees_au AFTER UPDATE ON board_task_assignees
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = version + 1
    WHERE id = NEW.task_id;
    UPDATE board_tasks SET hlc = wd_sync_hlc(hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = version + 1
    WHERE id = OLD.task_id AND OLD.task_id IS NOT NEW.task_id;
END;

CREATE TRIGGER wd_sync_board_task_assignees_ad AFTER DELETE ON board_task_assignees
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = version + 1
    WHERE id = OLD.task_id;
END;
