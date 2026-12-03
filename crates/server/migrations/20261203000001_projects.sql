-- Workdesk sync server — protocol version 3 (docs/sync-protocol.md): per-field merge and projects (shared boards).
-- Additive only (see src/db.rs): the previous binary keeps running on this schema. It does not know the new columns
-- and tables; the columns it writes into are unchanged.

-- Field stamps of a personal record: a JSON object `{"<data key or deleted>": "<hlc>/<device_id>"}`, complete for
-- the version stored. `field_hlcs_stamp` is the record stamp (`<hlc>/<device_id>`) that version had: a row whose
-- stamp differs was written since by a binary that does not know field stamps (a rollback), and a row without them
-- was written before this migration; either way every field is at the record's stamp.
ALTER TABLE records ADD COLUMN field_hlcs JSONB;
ALTER TABLE records ADD COLUMN field_hlcs_stamp TEXT COLLATE "C";

-- A project is a shared workspace: its id is its workspace id (a UUID the owner's client creates). `name` follows
-- the project's `workspaces` record, for invitations.
CREATE TABLE projects (
    id         UUID PRIMARY KEY,
    owner_id   UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX projects_owner_id_idx ON projects (owner_id);

-- Members by user id (the owner included, with role `owner`; exactly one per project).
CREATE TABLE project_members (
    project_id UUID NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    user_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role       TEXT NOT NULL,
    joined_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, user_id),
    CONSTRAINT project_members_role CHECK (role IN ('owner', 'editor'))
);
CREATE INDEX project_members_user_id_idx ON project_members (user_id);
CREATE UNIQUE INDEX project_members_one_owner ON project_members (project_id) WHERE role = 'owner';

-- Pending invitations, by email address, trimmed and lowercased by the server exactly like `users.email` (Rust's
-- lowercase, so no CHECK against PostgreSQL's `lower()`, which can differ for some letters). The server sends no
-- email: the account whose current address matches sees the invitation when it lists its projects.
CREATE TABLE project_invites (
    project_id UUID NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    email      TEXT NOT NULL,
    invited_by UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    invited_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, email)
);
CREATE INDEX project_invites_email_idx ON project_invites (email);

-- Records of a project, stored once per project: the same columns as `records`, keyed by the project instead of a
-- user. `server_seq` comes from the same global sequence; pushes to one project are serialized (the push locks the
-- project's row), so a project's sequence numbers become visible in increasing order.
CREATE TABLE project_records (
    project_id       UUID NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    entity           TEXT NOT NULL,
    id               TEXT NOT NULL,
    workspace_id     TEXT NOT NULL,
    data             JSONB,
    field_hlcs       JSONB,
    field_hlcs_stamp TEXT COLLATE "C",
    version          BIGINT NOT NULL,
    hlc              TEXT COLLATE "C" NOT NULL,
    deleted          BOOLEAN NOT NULL,
    device_id        TEXT COLLATE "C" NOT NULL,
    server_seq       BIGINT NOT NULL,
    updated_at       BIGINT NOT NULL,
    PRIMARY KEY (project_id, entity, id)
);
CREATE UNIQUE INDEX project_records_project_seq_key ON project_records (project_id, server_seq);
