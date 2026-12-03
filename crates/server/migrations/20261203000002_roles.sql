-- Workdesk sync server — protocol version 4 (docs/sync-protocol.md → Projects → Roles): developers, who see and change
-- only the tasks assigned to them, and the role an invitation gives. Managers keep the stored role `editor` (every
-- member before version 4).
--
-- Additive only (see src/db.rs): the previous binary keeps running on this schema. It does not know `developer`, so
-- after a rollback developers would act as managers and see the whole board (DEPLOY.md → Updating).
ALTER TABLE project_members ADD COLUMN developer BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE project_invites ADD COLUMN developer BOOLEAN NOT NULL DEFAULT false;

-- A developer's pull looks up the task of each update and field value; a change of a task's assignees re-numbers its
-- updates and field values.
CREATE INDEX project_records_task_children_idx ON project_records (project_id, (data->>'task_id'))
    WHERE entity IN ('board_task_updates', 'board_field_values');
