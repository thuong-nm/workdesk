-- Workdesk sync server — task numbers and avatars (still protocol 4: new `data` keys and server behaviour only,
-- docs/sync-protocol.md → Projects → Task numbers, Avatars).
--
-- Additive only (see src/db.rs): the previous binary keeps running on this schema and ignores what is new. After a
-- rollback it stores pushed task numbers as they come; at its next start a newer binary checks every task's number
-- against these tables again (src/numbers.rs).

-- The number of every task a stream ever held, by task id: unique in the stream and never reused (a purged task keeps
-- its row, so its number stays taken). One table per kind of stream, keyed like `records` and `project_records`.
CREATE TABLE task_numbers (
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    task_id TEXT NOT NULL,
    number  BIGINT NOT NULL,
    PRIMARY KEY (user_id, task_id),
    CONSTRAINT task_numbers_positive CHECK (number >= 1)
);
CREATE UNIQUE INDEX task_numbers_number_key ON task_numbers (user_id, number);

CREATE TABLE project_task_numbers (
    project_id UUID NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    task_id    TEXT NOT NULL,
    number     BIGINT NOT NULL,
    PRIMARY KEY (project_id, task_id),
    CONSTRAINT project_task_numbers_positive CHECK (number >= 1)
);
CREATE UNIQUE INDEX project_task_numbers_number_key ON project_task_numbers (project_id, number);

-- An account's avatar: the picture of its Google account (taken at each sign-in) and the one its owner uploaded
-- instead, each a `data:image/…;base64,…` URL, '' = none. The avatar shown is the uploaded one, else Google's.
ALTER TABLE users ADD COLUMN google_avatar TEXT NOT NULL DEFAULT '';
ALTER TABLE users ADD COLUMN custom_avatar TEXT NOT NULL DEFAULT '';
