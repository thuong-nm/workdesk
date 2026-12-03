-- Workdesk schema v6: a project's code and icon, a task's priority.
-- RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a new one instead.
--
-- Contract: docs/sync-protocol.md ("Entities", "Local schema"). Three new `data` keys of existing entities, so no
-- protocol bump: clients ignore keys they don't know and use the column default for missing ones, and the server
-- merges a pushed `data` into the stored one key by key, so an older client never erases them.
--   workspaces.code      a project's short code ('' = none): 2–10 characters A–Z / 0–9, starting with a letter, unique
--                        among the boards of a database (checked by core). Set by the project's owner.
--   workspaces.icon      a project's icon ('' = none): 'emoji:<text>' or 'data:image/(png|jpeg|webp);base64,<…>'.
--   board_tasks.priority 'urgent' | 'high' | 'medium' | 'low'; NULL = none.
--
-- Existing rows. This device never set these keys, yet a row may carry a stamp newer than a value another device set:
-- a version that did not know the key dropped it when it stored the row, and then stamped the row with its own later
-- edits. So the new keys' field stamps are written out at the lowest stamp ('000000000000000-00000/server', the stamp
-- the server registers projects with): an empty value from here never wins over a value set anywhere. And every pull
-- cursor starts again from 0, so the values already on the server arrive at the next sync (re-applying the rest
-- changes nothing). The update triggers are dropped before these writes, so they stamp nothing, and created again
-- below with the new keys.

DROP TRIGGER wd_sync_workspaces_au;
DROP TRIGGER wd_sync_board_tasks_au;
DROP TRIGGER wd_sync_board_task_assignees_ai;
DROP TRIGGER wd_sync_board_task_assignees_au;
DROP TRIGGER wd_sync_board_task_assignees_ad;

ALTER TABLE workspaces ADD COLUMN code TEXT NOT NULL DEFAULT '';
ALTER TABLE workspaces ADD COLUMN icon TEXT NOT NULL DEFAULT '';
ALTER TABLE board_tasks ADD COLUMN priority TEXT;

UPDATE workspaces SET field_hlcs = json_set(
    CASE WHEN json_valid(field_hlcs) AND json_type(field_hlcs) = 'object' THEN field_hlcs ELSE '{}' END,
    '$.code', '000000000000000-00000/server',
    '$.icon', '000000000000000-00000/server');

UPDATE board_tasks SET field_hlcs = json_set(
    CASE WHEN json_valid(field_hlcs) AND json_type(field_hlcs) = 'object' THEN field_hlcs ELSE '{}' END,
    '$.priority', '000000000000000-00000/server');

UPDATE sync_state SET value = '0' WHERE key = 'last_pulled_seq';
UPDATE projects SET last_pulled_seq = 0;

CREATE TRIGGER wd_sync_workspaces_au AFTER UPDATE ON workspaces
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE workspaces SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'name', OLD.name IS NOT NEW.name,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'code', OLD.code IS NOT NEW.code,
            'icon', OLD.icon IS NOT NEW.icon,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_tasks_au AFTER UPDATE ON board_tasks
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'column_id', OLD.column_id IS NOT NEW.column_id,
            'title', OLD.title IS NOT NEW.title,
            'type_id', OLD.type_id IS NOT NEW.type_id,
            'source', OLD.source IS NOT NEW.source,
            'description', OLD.description IS NOT NEW.description,
            'sort_key', OLD.sort_key IS NOT NEW.sort_key,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'start_date', OLD.start_date IS NOT NEW.start_date,
            'due_date', OLD.due_date IS NOT NEW.due_date,
            'priority', OLD.priority IS NOT NEW.priority,
            'deleted', OLD.deleted IS NOT NEW.deleted,
            'assignees', 0)
    WHERE id = NEW.id;
END;

-- Assignees travel inside their task, as in 0005_projects.sql (now with `priority` among the unchanged keys).
CREATE TRIGGER wd_sync_board_task_assignees_ai AFTER INSERT ON board_task_assignees
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = version + 1,
        field_hlcs = wd_sync_fields(field_hlcs, hlc || '/' || device_id,
            'assignees', 1,
            'column_id', 0,
            'title', 0,
            'type_id', 0,
            'source', 0,
            'description', 0,
            'sort_key', 0,
            'created_at', 0,
            'updated_at', 0,
            'start_date', 0,
            'due_date', 0,
            'priority', 0,
            'deleted', 0)
    WHERE id = NEW.task_id;
END;

CREATE TRIGGER wd_sync_board_task_assignees_au AFTER UPDATE ON board_task_assignees
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = version + 1,
        field_hlcs = wd_sync_fields(field_hlcs, hlc || '/' || device_id,
            'assignees', 1,
            'column_id', 0,
            'title', 0,
            'type_id', 0,
            'source', 0,
            'description', 0,
            'sort_key', 0,
            'created_at', 0,
            'updated_at', 0,
            'start_date', 0,
            'due_date', 0,
            'priority', 0,
            'deleted', 0)
    WHERE id = NEW.task_id;
    UPDATE board_tasks SET hlc = wd_sync_hlc(hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = version + 1,
        field_hlcs = wd_sync_fields(field_hlcs, hlc || '/' || device_id,
            'assignees', 1,
            'column_id', 0,
            'title', 0,
            'type_id', 0,
            'source', 0,
            'description', 0,
            'sort_key', 0,
            'created_at', 0,
            'updated_at', 0,
            'start_date', 0,
            'due_date', 0,
            'priority', 0,
            'deleted', 0)
    WHERE id = OLD.task_id AND OLD.task_id IS NOT NEW.task_id;
END;

CREATE TRIGGER wd_sync_board_task_assignees_ad AFTER DELETE ON board_task_assignees
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_tasks SET hlc = wd_sync_hlc(hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = version + 1,
        field_hlcs = wd_sync_fields(field_hlcs, hlc || '/' || device_id,
            'assignees', 1,
            'column_id', 0,
            'title', 0,
            'type_id', 0,
            'source', 0,
            'description', 0,
            'sort_key', 0,
            'created_at', 0,
            'updated_at', 0,
            'start_date', 0,
            'due_date', 0,
            'priority', 0,
            'deleted', 0)
    WHERE id = OLD.task_id;
END;
