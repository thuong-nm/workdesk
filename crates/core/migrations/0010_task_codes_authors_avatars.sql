-- Workdesk schema v10: task numbers (task codes such as "WEB-00011"), a task's source detail, who created a task and
-- who wrote or caused an update, and people's avatars (DECISIONS D119–D123).
-- RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a new one instead.
--
-- Contract: docs/sync-protocol.md ("Entities", "Local schema"). New `data` keys of existing entities, so no protocol
-- bump (as in 0006 and 0007): clients ignore keys they don't know and use the column default for missing ones, and
-- the server merges a pushed `data` into the stored one key by key, so an older client never erases them.
--   board_tasks.number             the task's number on its board (NULL = none yet). A client numbers the tasks it
--                                  creates (the board's highest + 1); on a synced board the server keeps or replaces
--                                  that number so it is unique on the board, and numbers the tasks of older clients.
--   board_tasks.source_detail      Markdown: the task as its source has it (a ticket's text…); '' = none.
--   board_tasks.created_by         display name of who created it ('' = unknown, e.g. before 1.5).
--   board_tasks.created_by_person  that person's id on the task's board ('' = none: the personal board, Claude…).
--   board_task_updates.author_person  the author's person id on the board ('' = none), next to `author` (the name).
--   people.avatar                  '' or a data:image/(png|jpeg|webp);base64 URL. Written by the server on a
--                                  member's person (the account's picture); clients never set it.
--
-- Existing rows get the new keys' field stamps at the lowest stamp ('000000000000000-00000/server') and every pull
-- cursor starts again from 0, for the reason 0006 gives: a version that did not know a key may hold a row with a
-- newer stamp than a value set elsewhere, and its empty value must never win. The existing tasks are numbered here in
-- the order they were created, at that lowest stamp too: on a synced board the server's numbers win when they
-- arrive (they are the same unless this device holds only part of the board). The update triggers that list a
-- table's keys are dropped before these writes, so they stamp nothing, and created again below with the new keys.

DROP TRIGGER wd_sync_people_au;
DROP TRIGGER wd_sync_board_tasks_au;
DROP TRIGGER wd_sync_board_task_assignees_ai;
DROP TRIGGER wd_sync_board_task_assignees_au;
DROP TRIGGER wd_sync_board_task_assignees_ad;
DROP TRIGGER wd_sync_board_task_updates_au;

ALTER TABLE people ADD COLUMN avatar TEXT NOT NULL DEFAULT '';
ALTER TABLE board_tasks ADD COLUMN number INTEGER;
ALTER TABLE board_tasks ADD COLUMN source_detail TEXT NOT NULL DEFAULT '';
ALTER TABLE board_tasks ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE board_tasks ADD COLUMN created_by_person TEXT NOT NULL DEFAULT '';
ALTER TABLE board_task_updates ADD COLUMN author_person TEXT NOT NULL DEFAULT '';

UPDATE board_tasks SET number = (
    SELECT n FROM (
        SELECT id, ROW_NUMBER() OVER (PARTITION BY workspace_id ORDER BY created_at, id) AS n FROM board_tasks
    ) AS numbered
    WHERE numbered.id = board_tasks.id);

CREATE INDEX board_tasks_number ON board_tasks (workspace_id, number);

UPDATE people SET field_hlcs = json_set(
    CASE WHEN json_valid(field_hlcs) AND json_type(field_hlcs) = 'object' THEN field_hlcs ELSE '{}' END,
    '$.avatar', '000000000000000-00000/server');

UPDATE board_tasks SET field_hlcs = json_set(
    CASE WHEN json_valid(field_hlcs) AND json_type(field_hlcs) = 'object' THEN field_hlcs ELSE '{}' END,
    '$.number', '000000000000000-00000/server',
    '$.source_detail', '000000000000000-00000/server',
    '$.created_by', '000000000000000-00000/server',
    '$.created_by_person', '000000000000000-00000/server');

UPDATE board_task_updates SET field_hlcs = json_set(
    CASE WHEN json_valid(field_hlcs) AND json_type(field_hlcs) = 'object' THEN field_hlcs ELSE '{}' END,
    '$.author_person', '000000000000000-00000/server');

UPDATE sync_state SET value = '0' WHERE key = 'last_pulled_seq';
UPDATE projects SET last_pulled_seq = 0;

CREATE TRIGGER wd_sync_people_au AFTER UPDATE ON people
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE people SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'name', OLD.name IS NOT NEW.name,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'avatar', OLD.avatar IS NOT NEW.avatar,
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
            'number', OLD.number IS NOT NEW.number,
            'source_detail', OLD.source_detail IS NOT NEW.source_detail,
            'created_by', OLD.created_by IS NOT NEW.created_by,
            'created_by_person', OLD.created_by_person IS NOT NEW.created_by_person,
            'deleted', OLD.deleted IS NOT NEW.deleted,
            'assignees', 0)
    WHERE id = NEW.id;
END;

-- Assignees travel inside their task, as in 0005_projects.sql (now with the new keys among the unchanged ones).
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
            'number', 0,
            'source_detail', 0,
            'created_by', 0,
            'created_by_person', 0,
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
            'number', 0,
            'source_detail', 0,
            'created_by', 0,
            'created_by_person', 0,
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
            'number', 0,
            'source_detail', 0,
            'created_by', 0,
            'created_by_person', 0,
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
            'number', 0,
            'source_detail', 0,
            'created_by', 0,
            'created_by_person', 0,
            'deleted', 0)
    WHERE id = OLD.task_id;
END;

CREATE TRIGGER wd_sync_board_task_updates_au AFTER UPDATE ON board_task_updates
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_task_updates SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'task_id', OLD.task_id IS NOT NEW.task_id,
            'at', OLD.at IS NOT NEW.at,
            'text', OLD.text IS NOT NEW.text,
            'author', OLD.author IS NOT NEW.author,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'kind', OLD.kind IS NOT NEW.kind,
            'from_column', OLD.from_column IS NOT NEW.from_column,
            'to_column', OLD.to_column IS NOT NEW.to_column,
            'author_person', OLD.author_person IS NOT NEW.author_person,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;
