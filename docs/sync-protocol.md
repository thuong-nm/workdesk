# Workdesk sign-in & sync protocol

Contract between the sync server (`crates/server`) and the desktop client (`crates/core::account`,
`crates/core::sync`). Both sides follow this document exactly; change it first when the protocol changes. The second
half (*Client rules*) is binding for `crates/core` and the app even though it is not on the wire.

- **Protocol version: 2.** The client sends `Workdesk-Protocol: 2` on every `/v1/*` request; the server answers with
  its own version in the same header and still serves version 1. See [Versioning](#versioning).
- Base URL: `<server>/v1` (default server `https://workdesk.thuongnm.info.vn`; local development
  `http://127.0.0.1:8790`). JSON bodies, UTF-8.
- **Wire field names are `snake_case`** (the Tauri ↔ UI models are camelCase; see `docs/ipc.md`).
- Timestamps on the wire are integers, milliseconds since the Unix epoch.
- Authenticated endpoints take `Authorization: Bearer <access_token>`.
- Request bodies are limited to **5 MiB** (`413 payload_too_large`).

## Versioning

The app updates itself one installation at a time, so a server must keep serving clients that are one protocol
version behind it.

- `Workdesk-Protocol: <n>` request header, a positive integer. A request without it is treated as version 1.
- The server supports its current version `N` and `N − 1`. Any other value → `426 unsupported_protocol` ("Update
  Workdesk to keep syncing."). Clients show that message and stop syncing until updated.
- Every response carries `Workdesk-Protocol: <N>` (the server's current version).
- Rules for a new version: the server is deployed first; it keeps the `N − 1` behaviour for requests that say
  `N − 1`; fields are only added (never renamed or retyped); a new entity is only sent to clients that announce a
  version that knows it. Record `data` objects may gain fields at any time: clients ignore unknown fields and use
  the local column default for missing ones. Fields are never removed from `data`, and a client clears a field by
  sending it as `null`, never by leaving it out: the server merges a pushed `data` into the stored one key by key
  (see [`POST /push`](#post-push)), so the push of a client that does not know a newer field keeps that field's
  stored value instead of erasing it on every device.
- Every entity carries the version that introduced it (see [Entities](#entities)). For a request in an older version
  the server behaves as if newer entities did not exist:
  - **push**: a record of a newer entity is `400 validation` naming `records[i].entity`, exactly like an unknown
    entity (nothing of the request is stored);
  - **pull**: only records of entities the request's version knows are selected; `limit`, `has_more` and `next_seq`
    count only those (see [`GET /pull`](#get-pullsinceseqlimitn)). Records of newer entities are never sent to that
    client, and its cursor can move past them; it gets them by pulling again from 0 once updated (`pull_protocol`,
    see [Local schema](#local-schema)).
  - A rejected push returns the stored version of the pushed record, so its entity is one the request's version
    knows; it needs no filter.

| Version | Change |
|---|---|
| 1 | First version (Workdesk 0.1.0). |
| 2 | Entity notes (Workdesk 0.1.1). A version-1 client is served without it. |

## Errors

Every non-2xx response under `/v1/` has this body:

```json
{ "error": { "code": "validation", "message": "records[3].hlc is not a valid HLC.", "fields": { "records[3].hlc": "…" } } }
```

`fields` is present only for `validation`. `message` is a sentence a user can read; it never contains a token,
an internal error or SQL.

| HTTP | code | when |
|---|---|---|
| 400 | `validation` | bad input: malformed JSON, unknown entity (or one newer than the request's version), wrong `workspace_id`, bad HLC, more than 500 records, bad query parameters |
| 401 | `unauthorized` | missing / malformed / expired access token, or its session was revoked |
| 401 | `invalid_token` | unknown, expired or revoked refresh token; unknown / used / expired Google exchange code; PKCE verifier mismatch |
| 401 | `token_reused` | an already-rotated refresh token was presented; the whole session is revoked |
| 404 | `not_found` | unknown route; Google endpoints when Google is not configured |
| 405 | `method_not_allowed` | known route, wrong method |
| 413 | `payload_too_large` | request body over 5 MiB |
| 426 | `unsupported_protocol` | `Workdesk-Protocol` outside `[N − 1, N]` |
| 429 | `rate_limited` | too many requests (`Retry-After` header, seconds) |
| 500 | `internal` | anything else (nothing internal leaked) |

## Objects

```jsonc
// User. workspace_id is issued by the server when the account is created: one workspace per account.
{ "id": "uuid", "email": "a@gmail.com", "name": "Ada", "workspace_id": "uuid", "created_at": 1731340800000 }

// Tokens (returned by google/exchange and refresh)
{ "user": User, "access_token": "jwt", "refresh_token": "opaque", "expires_in": 900, "session_id": "uuid" }
```

- **Access token**: JWT HS256 signed with `JWT_SECRET`, 15 minutes, claims `sub` (user id), `sid` (session id),
  `iat`, `exp`. The server rejects tokens whose session is revoked. The user id used by every query comes from
  `sub`, never from the request.
- **Refresh token**: opaque random string (32 random bytes, base64url), 30 days, stored **hashed** (SHA-256),
  bound to one session (= one sign-in on one device). Every refresh **rotates** it; presenting an already-rotated
  token revokes the whole session and returns `401 token_reused`.

## Auth endpoints (`/v1/auth/*`)

There is no email/password sign-in and the server sends no email. The only sign-in is Google.

| Method & path | Auth | Input | Response |
|---|---|---|---|
| `GET /providers` | – | – | `200 {"providers": ["google"]}`, or `{"providers": []}` when Google is not configured. |
| `GET /google/start` | – (browser) | query, see below | `302` to Google; `400` HTML page for invalid input; `404` HTML page when Google is off. |
| `GET /google/callback` | – (browser, from Google) | query `code` + `state`, or `error` + `state` | `302` to the app's `redirect_uri` (see below); `400` HTML page for an unknown / used / expired flow. |
| `POST /google/exchange` | – | `{code, code_verifier, device_id, device_name}` | `200 Tokens` (a new session); `401 invalid_token` when the code is unknown, used or expired, or the verifier does not match (the code is burnt either way); `400 validation` for a malformed body, e.g. a verifier outside 43–128 chars `[A-Za-z0-9-._~]` (the code is not burnt). |
| `POST /refresh` | – | `{refresh_token}` | `200 Tokens` with a new refresh token; `401 invalid_token` / `token_reused`. |
| `POST /logout` | Bearer | – | `204`; revokes the current session (its refresh tokens stop working at once). |
| `GET /me` | Bearer | – | `200 {"user": User}` |

`device_id` (≤ 64 chars) and `device_name` (≤ 100 chars) are optional and informational; the server stores them with
the session.

### Sign in with Google

Enabled when the server has both `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` (a Google OAuth client of type
*Web application* whose authorized redirect URI is `<PUBLIC_URL>/v1/auth/google/callback`). The client secret
exists only on the server; the app has no Google client id or secret.

1. The app creates a PKCE pair (`code_verifier`: 43–128 chars `[A-Za-z0-9-._~]`; `code_challenge` =
   base64url-no-pad(SHA-256(verifier)), 43 chars) and a random `state` (8–128 chars `[A-Za-z0-9-._~]`), listens on
   `http://127.0.0.1:<random port>/callback`, and opens the system browser at
   `<server>/v1/auth/google/start?redirect_uri=…&state=…&code_challenge=…&code_challenge_method=S256`.
2. `start` validates the input — `redirect_uri` must be `http://127.0.0.1:<port>/…`, `http://localhost:<port>/…`
   or `http://[::1]:<port>/…` with an explicit port and no query or fragment; `code_challenge_method` must be
   `S256` — stores a *flow* (10 minutes, single use) and redirects to Google's authorization endpoint with
   `response_type=code`, `scope=openid email profile`, `prompt=select_account`, the server's own `state`, `nonce`
   and PKCE challenge.
3. `callback` looks up the flow by Google's `state` (unknown / used / expired → `400` page), exchanges Google's code
   at Google's token endpoint (with the server's PKCE verifier and the client secret) and reads the ID token
   returned over TLS. It checks `iss` (`https://accounts.google.com` or `accounts.google.com`), `aud` (= the client
   id), `exp` (not past), `nonce` (= the flow's) and `email_verified` (= true). The signature is not re-checked: the
   token comes straight from Google's token endpoint over TLS (OIDC Core §3.1.3.7).
   - Success: finds the user linked to that Google `sub`, else creates one (new `workspace_id`). Accounts are
     matched by `sub` only, never by email: a Google account with another `sub` gets an account of its own even
     when its address equals an existing user's (an organisation may give an address to someone else). The user's
     `email` is updated to the Google account's current address on each sign-in; it is informational and not
     unique. Then redirects to `redirect_uri?code=<one-time code>&state=<app state>`.
     The one-time code is random (32 bytes, base64url), stored hashed, bound to the app's `code_challenge`, valid
     2 minutes, single use.
   - Failure: redirects to `redirect_uri?error=<access_denied | email_not_verified | provider_error>&state=<app state>`.
4. The app checks that `state` equals its own (else it ignores the request and keeps waiting), answers the browser
   with a small "You can close this tab" page, and calls `POST /google/exchange` with the code and its
   `code_verifier`.

`start`, `callback`, `exchange` and `refresh` are rate limited per client IP (see [Limits](#limits)).

## Sync endpoints (`/v1/sync/*`, Bearer)

### Entities

The entity name is the client's table name. Allow-list, in **dependency order** (a record may only reference
records of entities listed before it), with the protocol version that introduced each entity:

| # | entity | since | `data` fields (besides the envelope) |
|---|---|---|---|
| 1 | `workspaces` | 1 | `name`, `created_at`, `updated_at` |
| 2 | `people` | 1 | `name`, `created_at`, `updated_at` |
| 3 | `board_columns` | 1 | `name`, `color`, `sort_key`, `created_at`, `updated_at` |
| 4 | `board_task_types` | 1 | `name`, `color`, `sort_key`, `created_at`, `updated_at` |
| 5 | `board_tasks` | 1 | `column_id`, `title`, `type_id` (string or `null`), `source`, `description`, `sort_key`, `assignees` (array of person ids, in order), `created_at`, `updated_at` |
| 6 | `notes` | 2 | `title`, `body` (Markdown text, up to about 1 MiB), `pinned` (integer 0/1), `created_at`, `updated_at` |

- `board_task_assignees` is **not** an entity: a task's assignees travel inside the task's `data` as an ordered
  list of `people` ids and win or lose together with the task.
- Never synced: `app_settings`, `sync_state`, `sync_purged`, `sync_inbox`.
- A client skips records of entities it does not know. The server rejects unknown entities and entities newer than
  the request's version (`400 validation`), and never sends a client records of an entity newer than its version
  (see [Versioning](#versioning)). So the server is updated before clients that send a new entity.

### Record

```jsonc
// As pushed by a client
{
  "entity": "board_tasks",
  "id": "uuid",                       // ≤ 64 chars
  "workspace_id": "uuid",             // must be the account's workspace_id
  "data": { /* fields above */ },     // null = purged (deleted for good)
  "version": 3,                       // integer ≥ 0, informational (edit counter)
  "hlc": "001731340800000-00000",
  "deleted": false,                   // soft delete (the trash for tasks); true when data is null
  "device_id": "uuid"                 // the device that made this version, ≤ 64 chars
}
// As returned by the server (pull, rejected): the same fields plus
{ "server_seq": 42, "updated_at": 1731340800000 }   // updated_at = when the server stored it
```

The server treats `data` as an opaque JSON object (it only checks that it is an object or `null`, and merges its
top-level keys into the stored ones on push, see [`POST /push`](#post-push)). JSONB cannot hold
U+0000: clients send NUL characters inside strings as U+FFFD and the server replaces any that remain. NUL in an
envelope field is `400 validation`. For entity `workspaces` the `id` must equal the account's `workspace_id`.

### HLC and conflicts

Hybrid logical clock string `"{wall_ms:015}-{counter:05}"` (15-digit zero-padded milliseconds, `-`, 5-digit
zero-padded counter), e.g. `001731340800000-00007`. Fixed width ⇒ **string comparison = clock order**. The server
checks the format (`^\d{15}-\d{5}$`). Two versions of a record are ordered by `hlc`, then by `device_id` (string
comparison); the greater pair wins (**last writer wins**, per record). A delete (soft or purge) is a version like
any other and wins or loses the same way.

### `POST /push`

Body `{"records": [Record]}`, at most 500 records (`400 validation` otherwise) and at most 5 MiB (`413`). All records
are validated before anything is stored; one invalid record rejects the whole request with `400 validation` naming
it in `fields`. A record of an entity newer than the request's version is invalid like an unknown entity
(`records[i].entity`).
For each record, atomically per (user, entity, id):

- no stored record → store it, **accepted**;
- `(incoming.hlc, incoming.device_id) > (stored.hlc, stored.device_id)` → replace, **accepted** (`data` is merged,
  see below);
- equal pair → idempotent retry, **accepted** with the stored `server_seq` (no new seq);
- otherwise → **rejected**; the stored record is returned (same entity and id as the pushed one).

When a version replaces the stored one, every envelope field is replaced, but `data` is **merged key by key**
(top level only): a key the pushed object contains replaces the stored one (a `null` value included, which is how a
field is cleared); a stored key the pushed object lacks keeps its stored value; a value that is itself an object or
array is replaced whole. A purge (`data: null`) replaces the stored `data` with `null`, and the first version pushed
after a purge (stored `data` is `null`) is stored as pushed. So a client that does not know a field added later
(one protocol version older, see [Versioning](#versioning)) never erases it. Pulls and rejections return the merged
`data`.

Every accepted change gets a new, strictly increasing `server_seq`. Pushes of one user are serialized, so a pull can
never skip a sequence number that becomes visible later.

```json
{ "accepted": [{"entity": "board_tasks", "id": "…", "server_seq": 43}],
  "rejected": [{"entity": "board_tasks", "id": "…", "server_record": { "…": "Record with server_seq" }}] }
```

### `GET /pull?since=<seq>&limit=<n>`

`since` defaults to 0, `limit` defaults to 500 (1–500). Returns the caller's records with `server_seq > since` of
the entities the request's version knows (see [Entities](#entities)), ordered by `server_seq` ascending (including
the caller's own pushes and tombstones):

```json
{ "records": [Record], "next_seq": 42, "has_more": false }
```

`next_seq` = `server_seq` of the last returned record, or `since` when none. `has_more` = more records **of those
entities** follow. Records of newer entities are left out by the query itself: they neither take a place in `limit`
nor make `has_more` true, and `next_seq` can be greater than some of their `server_seq`s. Version 2 sees every
entity; version 1 sees all but `notes`. Clients pull until `has_more` is false. Records reference each other across
pages (a task can come before the column it is in); see *Applying a pull*.

A page also stops at about **4 MiB** of record `data` (counted as the JSON text the server stores), so that a page
of big notes (each up to 1 MiB) stays about the size of a push batch instead of 500 MiB: it can hold fewer than
`limit` records while `has_more` is true. A page always holds at least one record, so a single record larger than the budget comes alone.
Clients must not take a short page for the end; only `has_more` says that.

### Isolation

Every record is stored under the user id taken from the access token (primary key `(user_id, entity, id)`). Push
never reads or changes another user's records, even with the same `id`; pull and every other query filter by that
user id. No endpoint takes a user id or workspace id that selects whose data is read.

## Limits

| What | Limit |
|---|---|
| Request body | 5 MiB (`413`) |
| Records per push / per pull page | 500 |
| Record `data` per pull page | about 4 MiB, at least one record (see [`GET /pull`](#get-pullsinceseqlimitn)) |
| `GET /v1/auth/google/start`, `GET /v1/auth/google/callback` | 20 per minute per client IP |
| `POST /v1/auth/google/exchange` | 10 per minute per client IP |
| `POST /v1/auth/refresh` | 30 per minute per client IP |

Each row is its own bucket (`start` and `callback` are counted separately). `429 rate_limited` carries
`Retry-After` (seconds) and has the JSON error body, also on the browser routes. Behind a reverse proxy the client IP is taken from
`X-Forwarded-For` / `X-Real-IP` only when the server is told to trust them (`TRUST_PROXY=true`).

## Other routes

- `GET /healthz` (and `HEAD`) → `200 {"status":"ok","protocol":2}` when the database answers, else
  `503 {"status":"unavailable","protocol":2}` (`protocol` = the server's current version). Not versioned (no `426`).
  Used by deploy checks and by clients to probe connectivity.

---

# Client rules (`crates/core`, the app, the MCP server)

## Profiles and files

All files live in the **data folder**: the parent folder of `$WORKDESK_DB` when that is set, else
`<OS data dir>/io.github.thuongnm.workdesk/`.

| File | What |
|---|---|
| `workdesk.db` (or `$WORKDESK_DB`) | The **local** profile: used when nobody is signed in. Never synced. |
| `accounts/<user id>/workdesk.db` | One database per account that signed in on this device. `<user id>` must be a UUID. |
| `profile.json` | `{"active_user_id": "<uuid>" \| null, "server_url": "https://…", "email": "a@gmail.com" \| null}` — no secrets. Written atomically (temp file + rename). |

- The **active database** is `accounts/<active_user_id>/workdesk.db` when `profile.json` names a valid user id,
  else the local one. The app and the MCP server compute it with the same core function.
- The MCP server resolves the active database on every tool call and reopens its connection when it changed, so a
  sign-in or sign-out in the app is followed without restarting Claude. It never creates an account database: the
  app creates it (with its placeholder workspace) **before** writing `active_user_id`, and the MCP server reports
  an error for an account whose database is missing.
- Tokens are never stored in `profile.json`, SQLite or any other plain file: the refresh token goes to the OS
  keychain (service `io.github.thuongnm.workdesk`, one entry per server URL); the access token stays in memory.
  Where no keychain is available, the refresh token is kept in memory only (the user signs in again after a
  restart) and the app says so. Tokens never appear in logs or error messages.
- Several app instances on one computer share the keychain entry, and every refresh rotates the token. A refresh
  therefore presents the **keychain's** refresh token when it holds one (the one in memory only when it holds none
  or can't be read), so an instance never presents a token another instance has already rotated (which would make
  the server revoke the session for both). When the server refuses the token (`invalid_token` / `token_reused`) and
  the keychain now holds a different one (rotated or replaced in between), the refresh is retried once with it.
  Giving up deletes the keychain entry only if it still holds a token this instance presented. A refresh that
  answers for another account than the session's (another instance signed in with another account) ends this
  instance's session and leaves the keychain entry to that sign-in.

## Local schema

Migration `0003_sync.sql`; `notes` gets the same columns and triggers in the migration that creates it.

- Synced tables (`workspaces`, `people`, `board_columns`, `board_task_types`, `board_tasks`, `notes`) have four more
  columns: `hlc TEXT` (`''` = never stamped), `dirty INTEGER` (1 = must be pushed), `version INTEGER`,
  `device_id TEXT`.
- `sync_state(key, value)`: per-database bookkeeping — `device_id` (created by the migration),
  `account_workspace_id` (marks an account database and the workspace it is bound to), `last_pulled_seq` (the pull
  cursor), `pull_protocol`, `last_sync_at`, `first_pull_done`, `pending_import`.
- `pull_protocol` = the protocol version the pull cursor was built with (missing = 1). Before pulling, a client whose
  `pull_protocol` is lower than its `PROTOCOL_VERSION` sets `last_pulled_seq` to 0 and `pull_protocol` to its
  version in one transaction, then pulls as usual: the full pull is staged page by page like any other, so an
  interrupted one resumes from its staged cursor instead of starting over. A server filters newer entities for an
  older client, so that client's cursor may have moved past records it never received; re-applying known records
  changes nothing under last-writer-wins. This full pull is not a *first pull*: `first_pull_done` is left as it is.
- `sync_purged(entity, id, workspace_id, hlc, version, device_id)`: rows deleted for good locally, waiting to be
  pushed as `data: null` records.
- `sync_inbox(server_seq, entity, id, record)`: pulled records waiting to be applied (see below).
- **Stamping is done by SQLite triggers**, so every writer (app, MCP server, a future one) is synced without code of
  its own:
  - insert → `hlc = wd_sync_hlc(NULL)`, `dirty = 1`, `device_id` = this database's device id; clears a pending purge
    of the same id;
  - update (when the statement did not set `hlc` itself) → `hlc = wd_sync_hlc(OLD.hlc)`, `dirty = 1`, `device_id`,
    `version + 1`;
  - delete → a row in `sync_purged` with `hlc = wd_sync_hlc(OLD.hlc)`;
  - insert / update / delete on `board_task_assignees` → the task is stamped as updated.
  - Nothing is stamped while `wd_sync_suppressed()` returns 1 (the sync engine applying remote data on its own
    connection).
- SQL functions every connection registers before migrations run:
  - `wd_sync_hlc(prev)` — the next HLC of a **process-wide** clock, after first observing `prev` (the row's old HLC)
    when it is valid. The new value is therefore always greater than the row's previous one, even when another
    process (the MCP server) wrote it last.
  - `wd_sync_suppressed()` — `1` while this connection's sync engine applies remote data, else `0`.
- On open, the clock observes the largest HLC in the database (rows, `sync_purged`).

## Account databases and the default board

- An account database's workspace id is the account's `workspace_id` from the server. When the database is created,
  the workspace row is inserted as a **placeholder** (HLC `000000000000000-00000`, `dirty = 0`), so any version
  from the server wins over it and it is never pushed unless changed. Account databases are **not** seeded on open.
- After the **first successful pull** of an account database (`first_pull_done` not yet set):
  - if the server had **no records at all** for the account (the pull cursor is still 0 once the first pull has
    completed — not "this page was empty", so a first pull interrupted after staging some pages never seeds on
    resume), the account is new: the client writes the workspace row ("Personal") and seeds the default columns
    and types (`DEFAULT_COLUMNS`, `DEFAULT_TYPES`);
  - the seeded rows get **deterministic ids**: UUID v5 with the workspace id as namespace and
    `"board_columns/<name>"` / `"board_task_types/<name>"` as name. Two devices that sign in to the same new
    account at the same moment therefore create the *same* rows, which merge into 5 columns, never 10;
  - the seeded rows (workspace row included) carry the **lowest HLC** `000000000000000-00000`, `dirty = 1` (they are
    pushed), `version = 1` and this database's device id, written with stamping suppressed. Any real edit, made
    anywhere, therefore outranks a default: a device that seeded but could not push and then renamed a column keeps
    its rename even when another device seeds the still-empty account later. Two devices' seeds tie on the HLC and
    are settled by the device id (same ids, same names);
  - then `first_pull_done` is set, and a pending import (below) runs.
- The local database keeps its behaviour: seeded on first run with random ids.

## Copying local data into an account

On the first sign-in of an account on a device (its database file does not exist yet), if the local database has data
— at least one task (trash included) or person, or columns / types other than the default set — the app asks whether
to copy it into the account. If yes, `pending_import = "local"` is stored in the account database and the copy runs
right after the first successful pull (so the account's existing names are known):

- columns, types and people are matched **by name** (trimmed, case-insensitive, the same comparison as everywhere
  else) against **live** rows of the account; a match reuses the account's row, otherwise the local row is copied
  with its own id;
- tasks are copied with their own ids (trash included), with `column_id`, `type_id` and assignees mapped; a task id
  that already exists in the account is left alone, so a repeated copy never duplicates anything;
- a task the account **deleted for good** is never copied back: the copy would carry a newer HLC than the purge and
  bring the task back everywhere. A pulled purge of a task that has no row here leaves no trace in the database, so
  the apply step reports the ids of the `board_tasks` purge records (`data: null`) it applied or ignored, in memory,
  and the engine hands that set to the copy, which skips those ids — as well as ids waiting in `sync_purged`. The
  first complete pull always starts from seq 0 and its whole inbox is applied in one transaction right before the
  copy, so the set holds every purge of the account;
- the copy is ordinary writes in one transaction (stamped and pushed by the triggers); the local database is not
  changed.

## Sync cycle

A sync engine is bound to one account database **and** that account's session. It refuses to run (error
`wrong_account`) when the database's workspace id is not the signed-in user's `workspace_id`, and it is stopped
before the app switches profile, so one account's rows are never pushed with another account's token.

One cycle (serialized per database; the engine uses **its own connection** to the active account database):

1. **Push**: re-stamp rows whose `hlc` is not a valid HLC; collect dirty rows and `sync_purged` rows in HLC order;
   encode (`data` = the columns in the table above; a task's `assignees` read from `board_task_assignees` ordered by
   `position`); send in batches of ≤ 500 records **and** under 4 MiB of JSON (the request limit is 5 MiB; a note
   body alone may be up to 1 MiB). Accepted → mark clean only if the row's `hlc` still equals the pushed one (edits
   made meanwhile stay dirty); accepted purge → delete its `sync_purged` row. Rejected → the returned server record
   goes through *Applying a pull*.
2. **Pull**: from `last_pulled_seq` (from 0 when `pull_protocol` is older than the client's version, see
   [Local schema](#local-schema)), page by page; each page is stored in `sync_inbox` together with the new cursor in
   one transaction (crash-safe resume).
3. **Apply** the whole inbox in **one transaction**, with stamping suppressed, sorted by entity dependency order then
   `server_seq`, using `PRAGMA defer_foreign_keys = ON`. For each record (LWW by `(hlc, device_id)`):
   - remote greater than the local row → write it (`dirty = 0`, the record's `hlc`, `device_id`, `version`); purge
     (`data: null`) → delete the row; for a task, replace its assignees (positions 0…n−1, unknown person ids
     skipped);
   - equal → mark the local row clean (our own push came back);
   - smaller → ignore;
   - no local row, but a `sync_purged` entry: compare with it the same way;
   - a record whose references are missing locally (a task's `column_id`, a non-null `type_id`) stays in the inbox
     for the next cycle instead of failing the transaction; everything else is removed from the inbox;
   - a record for another `workspace_id` is dropped with a warning;
   - a remote purge of a row that local rows still reference (a column, type, person or workspace — nothing purges
     those today) is applied as a soft delete carrying the purge's version, so it can never fail the transaction.
4. **Repair**: when no live column is left (two devices deleted the last ones between them, each keeping one), the
   column deleted last (greatest `hlc`, then greatest id) is restored. Then live tasks whose column is deleted or
   missing move to the end of the default column. Both are ordinary, stamped writes, so the board always keeps a
   column and a task created on one device in a column deleted on another is never hidden.
5. Seed / import when this was the first successful pull (see above), then `last_sync_at` — written to the
   database only when the cycle changed something, so an idle cycle does not move `data_version` and reload the UI
   every minute (the published status keeps the time in memory).

When a cycle wrote anything, the app's own connection sees `PRAGMA data_version` change and the existing
`workdesk://data-changed` event reloads the UI — the same path as changes made by the MCP server.

## Scheduler

- Runs a cycle at start, a few seconds (**3 s**) after the last local change, every **60 s**, and on "Sync now".
- Local changes are noticed by polling `PRAGMA data_version` on the engine's own connection (every second): it moves
  for writes from the app's connection and from the MCP server alike.
- Network / server errors (`5xx`, timeouts, connection refused): back off exponentially (2 s → 5 min, with jitter),
  state `offline` or `error`; local work is never blocked. `401` after a failed refresh → state `signed_out`, stop.
  `426` → state `error` with code `unsupported_protocol`, stop until the app is updated.
- Published status: state (idle, syncing, offline, error, signed out, disabled), last sync time, pending changes,
  last error and its code. The app passes it to the UI as `SyncStatus` (camelCase, `state: 'signedOut'` etc.; see
  `docs/ipc.md` → Account & sync).

## Sign out

Stop the scheduler, then sign out **on this device at once**: drop the tokens from memory and delete the refresh
token from the keychain, set `active_user_id` to `null` and switch to the local profile — without waiting for the
network. The server session is ended in the background: `POST /v1/auth/logout` with the access token captured at
sign-out (when there is none or the server refuses it, one refresh with the captured refresh token first), best
effort and bounded by a timeout; it never writes anything back, so a sign-in made meanwhile keeps its new session.
Quitting before it finished leaves at most a server session that is never used again and expires. The same applies
to a session the app drops (a cancelled or abandoned sign-in). The account database stays on disk; signing in again
with the same account reopens it and continues from its cursor (no prompt, nothing duplicated).
