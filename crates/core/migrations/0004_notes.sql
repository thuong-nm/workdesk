-- Workdesk schema v4: notes. RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a new one instead.
--
-- A note is a Markdown document: a one-line title (like a file name) and a Markdown body. It has the common columns
-- (0001_init.sql) and the sync columns (0003_sync.sql), and it is synced: entity `notes` of docs/sync-protocol.md
-- (protocol version 2). It references nothing but its workspace.

CREATE TABLE notes (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    -- In the trash.
    deleted      INTEGER NOT NULL DEFAULT 0,
    title        TEXT NOT NULL,
    -- Markdown.
    body         TEXT NOT NULL DEFAULT '',
    pinned       INTEGER NOT NULL DEFAULT 0,
    hlc          TEXT NOT NULL DEFAULT '',
    dirty        INTEGER NOT NULL DEFAULT 1,
    version      INTEGER NOT NULL DEFAULT 1,
    device_id    TEXT NOT NULL DEFAULT ''
);
CREATE INDEX notes_order ON notes (workspace_id, deleted, pinned, updated_at);

-- Stamping, exactly as for the tables of 0003_sync.sql.
CREATE TRIGGER wd_sync_notes_ai AFTER INSERT ON notes
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE notes SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'notes' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_notes_au AFTER UPDATE ON notes
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE notes SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_notes_ad AFTER DELETE ON notes
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('notes', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;
