-- Workdesk schema v7: a task's timeline records its column changes (DECISIONS D94).
-- RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a new one instead.
--
-- Contract: docs/sync-protocol.md ("Entities", "Local schema"). Three new `data` keys of an existing entity, so no
-- protocol bump (as in 0006): clients ignore keys they don't know and use the column default for missing ones, and the
-- server merges a pushed `data` into the stored one key by key, so an older client never erases them.
--   board_task_updates.kind         '' = an update someone wrote; 'move' = the app recorded a column change.
--   board_task_updates.from_column  a column change: the name of the column the task left, as it was then ('' else).
--   board_task_updates.to_column    a column change: the name of the column it went to, as it was then ('' else).
-- A column change keeps its `text` ("Moved from “A” to “B”.") for the versions that do not know these keys.
--
-- Existing rows get the new keys' field stamps at the lowest stamp ('000000000000000-00000/server'), and every pull
-- cursor starts again from 0, for the reason 0006 gives: a version that did not know the keys may hold a row with a
-- newer stamp than a value set elsewhere, and its empty value must never win. The update trigger is dropped before
-- these writes, so it stamps nothing, and created again below with the new keys.

DROP TRIGGER wd_sync_board_task_updates_au;

ALTER TABLE board_task_updates ADD COLUMN kind TEXT NOT NULL DEFAULT '';
ALTER TABLE board_task_updates ADD COLUMN from_column TEXT NOT NULL DEFAULT '';
ALTER TABLE board_task_updates ADD COLUMN to_column TEXT NOT NULL DEFAULT '';

UPDATE board_task_updates SET field_hlcs = json_set(
    CASE WHEN json_valid(field_hlcs) AND json_type(field_hlcs) = 'object' THEN field_hlcs ELSE '{}' END,
    '$.kind', '000000000000000-00000/server',
    '$.from_column', '000000000000000-00000/server',
    '$.to_column', '000000000000000-00000/server');

UPDATE sync_state SET value = '0' WHERE key = 'last_pulled_seq';
UPDATE projects SET last_pulled_seq = 0;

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
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;
