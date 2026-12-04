-- The admin page (`/admin` on the website, `/v1/admin/*` here; DECISIONS D113) and the website's anonymous counts
-- (`POST /v1/stats/event`, D114). Additive only, like every migration (see src/db.rs).

-- Operator accounts of the admin page, created on the host with `workdesk-server --set-admin-password <username>`.
-- They are not Workdesk users: no Google identity, no workspace. `password_hash` is an argon2id PHC string.
CREATE TABLE admin_users (
    id            UUID PRIMARY KEY,
    username      TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_login_at TIMESTAMPTZ,
    CONSTRAINT admin_users_username_lowercase CHECK (username = lower(username))
);
CREATE UNIQUE INDEX admin_users_username_key ON admin_users (username);

-- One sign-in on the admin page: an opaque token in an HttpOnly cookie, stored as SHA-256.
CREATE TABLE admin_sessions (
    token_hash BYTEA PRIMARY KEY,
    admin_id   UUID NOT NULL REFERENCES admin_users (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX admin_sessions_admin_id_idx ON admin_sessions (admin_id);
CREATE INDEX admin_sessions_expires_at_idx ON admin_sessions (expires_at);

-- The website's counts per UTC day: `metric` is `view` (key: the page), `visitor` (key: '') or `download` (key: the
-- operating system of the button). Numbers only: no address, user agent or identifier is ever stored.
CREATE TABLE site_daily_counts (
    day    DATE NOT NULL,
    metric TEXT NOT NULL,
    key    TEXT NOT NULL DEFAULT '',
    count  BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (day, metric, key)
);
