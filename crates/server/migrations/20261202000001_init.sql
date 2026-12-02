-- Workdesk sign-in & sync server — schema for protocol version 1 (docs/sync-protocol.md).
-- Auth timestamps are TIMESTAMPTZ; `records.updated_at` is milliseconds since the Unix epoch (the wire format).

-- One account per person. `workspace_id` is issued here, once: one workspace per account.
-- `email` is informational (the Google account's current address), not unique and never used to find an account:
-- an address can pass to another person, who must get an account of their own (accounts are found by Google `sub`).
CREATE TABLE users (
    id           UUID PRIMARY KEY,
    email        TEXT NOT NULL,
    name         TEXT NOT NULL DEFAULT '',
    workspace_id UUID NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT users_email_lowercase CHECK (email = lower(email))
);
CREATE UNIQUE INDEX users_workspace_id_key ON users (workspace_id);

-- External accounts (provider + its stable user id, i.e. Google's `sub`); each one is an account of its own.
CREATE TABLE user_identities (
    provider   TEXT NOT NULL,
    subject    TEXT NOT NULL,
    user_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    email      TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, subject)
);
CREATE INDEX user_identities_user_id_idx ON user_identities (user_id);

-- One session per sign-in on one device.
CREATE TABLE sessions (
    id           UUID PRIMARY KEY,
    user_id      UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    device_id    TEXT NOT NULL DEFAULT '',
    device_name  TEXT NOT NULL DEFAULT '',
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at   TIMESTAMPTZ
);
CREATE INDEX sessions_user_id_idx ON sessions (user_id);

-- Opaque refresh tokens, stored as SHA-256. `rotated_at` is set when the token is exchanged; presenting a rotated
-- token again is a reuse and revokes the session.
CREATE TABLE refresh_tokens (
    token_hash BYTEA PRIMARY KEY,
    session_id UUID NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    rotated_at TIMESTAMPTZ
);
CREATE INDEX refresh_tokens_session_id_idx ON refresh_tokens (session_id);
CREATE INDEX refresh_tokens_expires_at_idx ON refresh_tokens (expires_at);

-- One browser sign-in: app → GET /v1/auth/google/start → Google → GET /v1/auth/google/callback → app (loopback
-- redirect with a one-time code) → POST /v1/auth/google/exchange. The flow (keyed by the hash of the state sent to
-- Google) lives 10 minutes and is used once; the one-time code (stored hashed) lives 2 minutes and is used once.
-- The server's PKCE verifier for Google is kept in clear: the token request needs it.
CREATE TABLE oauth_flows (
    state_hash        BYTEA PRIMARY KEY,
    provider          TEXT NOT NULL,
    provider_verifier TEXT NOT NULL,
    nonce             TEXT NOT NULL,
    app_redirect_uri  TEXT NOT NULL,
    app_state         TEXT NOT NULL,
    app_challenge     TEXT NOT NULL,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at        TIMESTAMPTZ NOT NULL,
    callback_at       TIMESTAMPTZ,
    user_id           UUID REFERENCES users (id) ON DELETE CASCADE,
    code_hash         BYTEA UNIQUE,
    code_expires_at   TIMESTAMPTZ,
    code_used_at      TIMESTAMPTZ
);
CREATE INDEX oauth_flows_expires_at_idx ON oauth_flows (expires_at);

-- Sync records, one row per (user, entity, id): the latest version only (tombstones included).
-- `server_seq` comes from one global sequence on every accepted change; pushes of one user are serialized (the push
-- transaction locks the user's row first), so a user's sequence numbers become visible in increasing order.
-- `hlc` / `device_id` use the "C" collation: comparisons are byte-wise, the clients' string order.
CREATE SEQUENCE records_server_seq AS BIGINT;

CREATE TABLE records (
    user_id      UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    entity       TEXT NOT NULL,
    id           TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    data         JSONB,
    version      BIGINT NOT NULL,
    hlc          TEXT COLLATE "C" NOT NULL,
    deleted      BOOLEAN NOT NULL,
    device_id    TEXT COLLATE "C" NOT NULL,
    server_seq   BIGINT NOT NULL,
    updated_at   BIGINT NOT NULL,
    PRIMARY KEY (user_id, entity, id)
);
ALTER SEQUENCE records_server_seq OWNED BY records.server_seq;
CREATE UNIQUE INDEX records_user_seq_key ON records (user_id, server_seq);
