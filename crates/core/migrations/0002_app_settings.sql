-- Workdesk schema v2. RELEASED MIGRATIONS ARE IMMUTABLE: never edit this file, add a new one instead.
--
-- Per-installation preferences (e.g. automatic updates). Not content: no common columns, never synced.
CREATE TABLE app_settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
