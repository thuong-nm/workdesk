-- Workdesk schema v8: drawings (DECISIONS D103–D110). RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a
-- new one instead.
--
-- A drawing is a title and a pin; what is drawn on it are its elements, each a row (and a sync record) of its own so
-- two devices drawing on one drawing keep both sides (entity `drawing_elements` of docs/sync-protocol.md, protocol 5).
-- Both tables live in the personal workspace only, like notes, and carry the common columns (0001_init.sql), the sync
-- columns (0003_sync.sql) and `field_hlcs` (0005_projects.sql): an element's properties are separate columns so the
-- per-field merge keeps a move made on one device and a text edit made on another.

CREATE TABLE drawings (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    -- In the trash.
    deleted      INTEGER NOT NULL DEFAULT 0,
    title        TEXT NOT NULL,
    pinned       INTEGER NOT NULL DEFAULT 0,
    hlc          TEXT NOT NULL DEFAULT '',
    dirty        INTEGER NOT NULL DEFAULT 1,
    version      INTEGER NOT NULL DEFAULT 1,
    device_id    TEXT NOT NULL DEFAULT '',
    field_hlcs   TEXT NOT NULL DEFAULT ''
);
CREATE INDEX drawings_order ON drawings (workspace_id, deleted, pinned, updated_at);

-- One stroke, shape, connector or text. Its id is made by the client (UUID v4). Deleting a drawing for good deletes its
-- elements (and their delete trigger records their purges).
CREATE TABLE drawing_elements (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    drawing_id   TEXT NOT NULL REFERENCES drawings (id) ON DELETE CASCADE,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    -- Erased from the drawing (undo clears it); purged 7 days later (D107).
    deleted      INTEGER NOT NULL DEFAULT 0,
    -- 'stroke' | 'shape' | 'connector' | 'text'; never changes.
    kind         TEXT NOT NULL,
    -- A shape's outline ('rect', 'diamond', 'ellipse', …) or a stroke's tool ('pen', 'highlighter'); '' otherwise.
    shape        TEXT NOT NULL DEFAULT '',
    -- Stacking order (base-62 fractional key, D8): later keys are drawn on top.
    sort_key     TEXT NOT NULL,
    -- The group it belongs to ('' = none).
    group_id     TEXT NOT NULL DEFAULT '',
    -- JSON: {"x","y","w","h","angle"} (shape, text) or {"points": [[x, y, pressure], …]} (stroke, connector).
    geometry     TEXT NOT NULL DEFAULT '{}',
    -- JSON: colours as palette roles, fill, width, dash, sloppiness, edges, font, size, alignment, opacity, seed,
    -- arrowheads.
    style        TEXT NOT NULL DEFAULT '{}',
    -- The text inside a shape, on a connector, or of a text element.
    text         TEXT NOT NULL DEFAULT '',
    -- JSON, connectors only: {"from": end, "to": end, "route": "straight" | "elbow"}, an end being
    -- {"element": id, "side": "n" | "e" | "s" | "w" | "auto"} or {"point": [x, y]}.
    binding      TEXT NOT NULL DEFAULT '{}',
    hlc          TEXT NOT NULL DEFAULT '',
    dirty        INTEGER NOT NULL DEFAULT 1,
    version      INTEGER NOT NULL DEFAULT 1,
    device_id    TEXT NOT NULL DEFAULT '',
    field_hlcs   TEXT NOT NULL DEFAULT ''
);
CREATE INDEX drawing_elements_drawing ON drawing_elements (drawing_id, deleted);

-- Stamping, exactly as for the tables of 0003_sync.sql and 0005_projects.sql.
CREATE TRIGGER wd_sync_drawings_ai AFTER INSERT ON drawings
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE drawings SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'drawings' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_drawings_au AFTER UPDATE ON drawings
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE drawings SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'title', OLD.title IS NOT NEW.title,
            'pinned', OLD.pinned IS NOT NEW.pinned,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_drawings_ad AFTER DELETE ON drawings
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('drawings', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;

CREATE TRIGGER wd_sync_drawing_elements_ai AFTER INSERT ON drawing_elements
WHEN wd_sync_suppressed() = 0
BEGIN
    UPDATE drawing_elements SET hlc = wd_sync_hlc(NULL), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), '')
    WHERE id = NEW.id;
    DELETE FROM sync_purged WHERE entity = 'drawing_elements' AND id = NEW.id;
END;

CREATE TRIGGER wd_sync_drawing_elements_au AFTER UPDATE ON drawing_elements
WHEN wd_sync_suppressed() = 0 AND NEW.hlc IS OLD.hlc
BEGIN
    UPDATE drawing_elements SET hlc = wd_sync_hlc(OLD.hlc), dirty = 1,
        device_id = coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''),
        version = OLD.version + 1,
        field_hlcs = wd_sync_fields(OLD.field_hlcs, OLD.hlc || '/' || OLD.device_id,
            'drawing_id', OLD.drawing_id IS NOT NEW.drawing_id,
            'kind', OLD.kind IS NOT NEW.kind,
            'shape', OLD.shape IS NOT NEW.shape,
            'sort_key', OLD.sort_key IS NOT NEW.sort_key,
            'group_id', OLD.group_id IS NOT NEW.group_id,
            'geometry', OLD.geometry IS NOT NEW.geometry,
            'style', OLD.style IS NOT NEW.style,
            'text', OLD.text IS NOT NEW.text,
            'binding', OLD.binding IS NOT NEW.binding,
            'created_at', OLD.created_at IS NOT NEW.created_at,
            'updated_at', OLD.updated_at IS NOT NEW.updated_at,
            'deleted', OLD.deleted IS NOT NEW.deleted)
    WHERE id = NEW.id;
END;

CREATE TRIGGER wd_sync_drawing_elements_ad AFTER DELETE ON drawing_elements
WHEN wd_sync_suppressed() = 0
BEGIN
    INSERT OR REPLACE INTO sync_purged (entity, id, workspace_id, hlc, version, device_id)
    VALUES ('drawing_elements', OLD.id, OLD.workspace_id, wd_sync_hlc(OLD.hlc), OLD.version + 1,
            coalesce((SELECT value FROM sync_state WHERE key = 'device_id'), ''));
END;
