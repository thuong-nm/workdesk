-- Workdesk schema v1. RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a new one instead
-- (installed apps update themselves and must open databases created by older versions).
--
-- Every content table has the same common columns: id (uuid v7), workspace_id, created_at, updated_at
-- (milliseconds since the Unix epoch) and deleted (soft delete flag).

CREATE TABLE workspaces (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted    INTEGER NOT NULL DEFAULT 0
);

-- People (assignees today; mentions in notes later). Shared by modules, hence no module prefix.
CREATE TABLE people (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted      INTEGER NOT NULL DEFAULT 0,
    name         TEXT NOT NULL
);
CREATE INDEX people_workspace ON people (workspace_id, deleted);

CREATE TABLE board_columns (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted      INTEGER NOT NULL DEFAULT 0,
    name         TEXT NOT NULL,
    -- A palette role (pencil, blue, yellow, green, pink, orange, red), never a raw colour.
    color        TEXT NOT NULL DEFAULT 'pencil',
    sort_key     TEXT NOT NULL
);
CREATE INDEX board_columns_order ON board_columns (workspace_id, deleted, sort_key);

CREATE TABLE board_task_types (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted      INTEGER NOT NULL DEFAULT 0,
    name         TEXT NOT NULL,
    color        TEXT NOT NULL DEFAULT 'yellow',
    sort_key     TEXT NOT NULL
);
CREATE INDEX board_task_types_order ON board_task_types (workspace_id, deleted, sort_key);

CREATE TABLE board_tasks (
    id           TEXT PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id),
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    deleted      INTEGER NOT NULL DEFAULT 0,
    column_id    TEXT NOT NULL REFERENCES board_columns (id),
    title        TEXT NOT NULL,
    type_id      TEXT REFERENCES board_task_types (id),
    -- Free text: where the task came from ("Slack", "Email from client A", a ticket URL).
    source       TEXT NOT NULL DEFAULT '',
    -- Markdown.
    description  TEXT NOT NULL DEFAULT '',
    sort_key     TEXT NOT NULL
);
CREATE INDEX board_tasks_order ON board_tasks (workspace_id, deleted, column_id, sort_key);

CREATE TABLE board_task_assignees (
    task_id   TEXT NOT NULL REFERENCES board_tasks (id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES people (id),
    position  INTEGER NOT NULL,
    PRIMARY KEY (task_id, person_id)
);
CREATE INDEX board_task_assignees_person ON board_task_assignees (person_id);
