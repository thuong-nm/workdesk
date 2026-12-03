-- Workdesk schema v5: projects, per-field merge (sync protocol 3), task dates, task updates and custom fields.
-- RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a new one instead.
--
-- Contract: docs/sync-protocol.md ("Local schema", "Projects on the client").
--
-- field_hlcs: the stamp ("<hlc>/<device_id>") of each wire key of the row (the `data` keys, a task's `assignees`, and
-- `deleted`) as a JSON object. '' or a key it lacks = the row's own stamp "<hlc>/<device_id>". The update triggers
-- below keep it: a key whose column the statement changed is left to the row's new stamp (dropped from the map), and
-- every other key the map lacks is first written out with the row's previous stamp, so a later merge can tell which
-- fields this device changed. They call one more SQL function that every connection registers before migrations
-- run:
--   wd_sync_fields(previous map, previous row stamp, key1, changed1, key2, changed2, ...)
-- The insert and delete triggers of 0003_sync.sql / 0004_notes.sql stay as they are (a new row starts with '': every
-- field at the insert's stamp; a purge is whole-record).

ALTER TABLE workspaces ADD COLUMN field_hlcs TEXT NOT NULL DEFAULT '';
ALTER TABLE people ADD COLUMN field_hlcs TEXT NOT NULL DEFAULT '';
ALTER TABLE board_columns ADD COLUMN field_hlcs TEXT NOT NULL DEFAULT '';
ALTER TABLE board_task_types ADD COLUMN field_hlcs TEXT NOT NULL DEFAULT '';
ALTER TABLE board_tasks ADD COLUMN field_hlcs TEXT NOT NULL DEFAULT '';
ALTER TABLE notes ADD COLUMN field_hlcs TEXT NOT NULL DEFAULT '';

-- A task's optional start and due dates: calendar dates without time or zone, ISO 'YYYY-MM-DD' (checked by core);
-- NULL = not set. Synced as the board_tasks data keys start_date / due_date.
ALTER TABLE board_tasks ADD COLUMN start_date TEXT;
ALTER TABLE board_tasks ADD COLUMN due_date TEXT;

-- A column's done flag: 1 = its tasks are finished (they get no due-date reminders). Synced as the board_columns data
-- key `done` (0/1). Columns named "Done" (trimmed, case-insensitive) start with 1; the update runs while the column's
-- stamping trigger is dropped (it is created again below), so it stamps nothing: the key sits at the row's own stamp
-- and every device derives the same value.
ALTER TABLE board_columns ADD COLUMN done INTEGER NOT NULL DEFAULT 0;
DROP TRIGGER wd_sync_board_columns_au;
UPDATE board_columns SET done = 1 WHERE lower(trim(name)) = 'done';

DROP TRIGGER wd_sync_workspaces_au;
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
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

DROP TRIGGER wd_sync_people_au;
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
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_columns_au AFTER UPDATE ON board_columns
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_columns SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'name', OLD.name IS NOT NEW.name,
            'color', OLD.color IS NOT NEW.color,
            'sort_key', OLD.sort_key IS NOT NEW.sort_key,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'done', OLD.done IS NOT NEW.done,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

DROP TRIGGER wd_sync_board_task_types_au;
CREATE TRIGGER wd_sync_board_task_types_au AFTER UPDATE ON board_task_types
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_task_types SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'name', OLD.name IS NOT NEW.name,
            'color', OLD.color IS NOT NEW.color,
            'sort_key', OLD.sort_key IS NOT NEW.sort_key,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

DROP TRIGGER wd_sync_board_tasks_au;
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
            'deleted', OLD.deleted IS NOT NEW.deleted,
            'assignees', 0)
    WHERE id = NEW.id;
END;

DROP TRIGGER wd_sync_notes_au;
CREATE TRIGGER wd_sync_notes_au AFTER UPDATE ON notes
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE notes SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'title', OLD.title IS NOT NEW.title,
            'body', OLD.body IS NOT NEW.body,
            'pinned', OLD.pinned IS NOT NEW.pinned,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

-- Assignees travel inside their task: any change stamps the task and gives its `assignees` key the new stamp. One
-- UPDATE that also changes `hlc`, so the task's own update trigger does not stamp it a second time.
DROP TRIGGER wd_sync_board_task_assignees_ai;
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
            'deleted', 0)
    WHERE id = NEW.task_id;
END;

DROP TRIGGER wd_sync_board_task_assignees_au;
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
            'deleted', 0)
    WHERE id = OLD.task_id AND OLD.task_id IS NOT NEW.task_id;
END;

DROP TRIGGER wd_sync_board_task_assignees_ad;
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
            'deleted', 0)
    WHERE id = OLD.task_id;
END;

-- A task's updates: a timeline of entries (when it happened, chosen by the user, and a text), newest first. Each
-- update is its own synced record (entity board_task_updates, protocol 3), so two members adding updates to one task
-- at the same time both keep theirs. Deleting a task for good deletes its updates (and their delete trigger records
-- their purges); in the trash they stay and come back with it.
CREATE TABLE board_task_updates (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    task_id      TEXT NOT NULL REFERENCES board_tasks (id) ON DELETE CASCADE,
    -- ms since the Unix epoch, UTC: when it happened (chosen by the user).
    at           INTEGER NOT NULL,
    -- Markdown.
    text         TEXT NOT NULL,
    -- Display name of who wrote it; may be empty.
    author       TEXT NOT NULL DEFAULT '',
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted      INTEGER NOT NULL DEFAULT 0,
    hlc          TEXT NOT NULL DEFAULT '',
    dirty        INTEGER NOT NULL DEFAULT 1,
    version      INTEGER NOT NULL DEFAULT 1,
    device_id    TEXT NOT NULL DEFAULT '',
    field_hlcs   TEXT NOT NULL DEFAULT ''
);
CREATE INDEX board_task_updates_order ON board_task_updates (task_id, deleted, at);

CREATE TRIGGER wd_sync_board_task_updates_ai AFTER INSERT ON board_task_updates
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_task_updates SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'board_task_updates' AND id = NEW.id;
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
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

-- Also fires for the rows a task's deletion removes (ON DELETE CASCADE), so their purges are pushed with the task's.
CREATE TRIGGER wd_sync_board_task_updates_ad AFTER DELETE ON board_task_updates
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('board_task_updates', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

-- Custom fields: a board's own task properties, as in Notion (entities board_fields and board_field_values, protocol
-- 3). A field belongs to one board (workspace): each project has its own, and so has the personal board, in the local
-- profile too.
-- Deleting a field is soft (deleted = 1): its values stay, hidden, and come back when it is restored.
CREATE TABLE board_fields (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    name         TEXT NOT NULL,
    -- text | number | select | multi_select | date | checkbox | url; never changed after creation.
    kind         TEXT NOT NULL,
    -- JSON array of {"id", "name", "color"} (select and multi_select; '[]' otherwise).
    options      TEXT NOT NULL DEFAULT '[]',
    show_on_card INTEGER NOT NULL DEFAULT 0,
    sort_key     TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted      INTEGER NOT NULL DEFAULT 0,
    hlc          TEXT NOT NULL DEFAULT '',
    dirty        INTEGER NOT NULL DEFAULT 1,
    version      INTEGER NOT NULL DEFAULT 1,
    device_id    TEXT NOT NULL DEFAULT '',
    field_hlcs   TEXT NOT NULL DEFAULT ''
);
CREATE INDEX board_fields_order ON board_fields (workspace_id, deleted, sort_key);

CREATE TRIGGER wd_sync_board_fields_ai AFTER INSERT ON board_fields
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_fields SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'board_fields' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_fields_au AFTER UPDATE ON board_fields
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_fields SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'name', OLD.name IS NOT NEW.name,
            'kind', OLD.kind IS NOT NEW.kind,
            'options', OLD.options IS NOT NEW.options,
            'show_on_card', OLD.show_on_card IS NOT NEW.show_on_card,
            'sort_key', OLD.sort_key IS NOT NEW.sort_key,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_fields_ad AFTER DELETE ON board_fields
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('board_fields', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

-- A task's value of a field: a record of its own, so two people filling in two fields of one task both keep theirs.
-- Its id is deterministic (UUID v5 of the workspace id and "board_field_values/<task_id>/<field_id>"), so two
-- devices setting the same field of the same task write one record. Deleting a task or a field for good deletes its
-- values (and their delete trigger records their purges).
CREATE TABLE board_field_values (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    task_id      TEXT NOT NULL REFERENCES board_tasks (id) ON DELETE CASCADE,
    field_id     TEXT NOT NULL REFERENCES board_fields (id) ON DELETE CASCADE,
    -- The wire value as JSON text (a string, a number, an array of option ids or 0/1); NULL = empty.
    value        TEXT,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted      INTEGER NOT NULL DEFAULT 0,
    hlc          TEXT NOT NULL DEFAULT '',
    dirty        INTEGER NOT NULL DEFAULT 1,
    version      INTEGER NOT NULL DEFAULT 1,
    device_id    TEXT NOT NULL DEFAULT '',
    field_hlcs   TEXT NOT NULL DEFAULT ''
);
CREATE INDEX board_field_values_task ON board_field_values (task_id);
CREATE INDEX board_field_values_field ON board_field_values (field_id);

CREATE TRIGGER wd_sync_board_field_values_ai AFTER INSERT ON board_field_values
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE board_field_values SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'board_field_values' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_field_values_au AFTER UPDATE ON board_field_values
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE board_field_values SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'task_id', OLD.task_id IS NOT NEW.task_id,
            'field_id', OLD.field_id IS NOT NEW.field_id,
            'value', OLD.value IS NOT NEW.value,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_board_field_values_ad AFTER DELETE ON board_field_values
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('board_field_values', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

-- The projects this database holds besides the personal workspace (account databases only; never synced). A
-- project's name is its `workspaces` row. members / invites: the server's lists (JSON, wire field names).
-- registered = 1 once the server confirmed the project (POST or GET /v1/projects); last_pulled_seq: its pull cursor.
CREATE TABLE projects (
    workspace_id    TEXT PRIMARY KEY NOT NULL,
    -- 'owner' | 'editor'
    role            TEXT NOT NULL,
    owner_id        TEXT NOT NULL DEFAULT '',
    members         TEXT NOT NULL DEFAULT '[]',
    invites         TEXT NOT NULL DEFAULT '[]',
    registered      INTEGER NOT NULL DEFAULT 0,
    last_pulled_seq INTEGER NOT NULL DEFAULT 0
);
