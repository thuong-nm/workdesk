# Workdesk sign-in & sync protocol

Contract between the sync server (`crates/server`) and the desktop client (`crates/core::account`,
`crates/core::sync`). Both sides follow this document exactly; change it first when the protocol changes. The second
half (*Client rules*) is binding for `crates/core` and the app even though it is not on the wire.

- **Protocol version: 5.** The client sends `Workdesk-Protocol: 5` on every `/v1/*` request; the server answers with
  its own version in the same header and still serves versions 4, 3 and 2. See [Versioning](#versioning).
- Base URL: `<server>/v1` (default server `https://workdesk.thuongnm.info.vn`; local development
  `http://127.0.0.1:8790`). JSON bodies, UTF-8.
- **Wire field names are `snake_case`** (the Tauri ↔ UI models are camelCase; see `docs/ipc.md`).
- Timestamps on the wire are integers, milliseconds since the Unix epoch.
- Authenticated endpoints take `Authorization: Bearer <access_token>`.
- Request bodies are limited to **5 MiB** (`413 payload_too_large`).

## Versioning

The app updates itself one installation at a time, so a server must keep serving clients that are one protocol
version behind it.

- `Workdesk-Protocol: <n>` request header, a positive integer. A request without it is treated as version 1. The
  two routes a browser opens during the Google sign-in (`GET /v1/auth/google/start` and `/callback`) are not
  versioned: a browser sends no header. Neither are `/v1/admin/*` (the website's admin page) and
  `/v1/stats/event` (the website's anonymous counts): the website calls them, not the app, and they are not part of
  this protocol (see `crates/server/src/admin.rs` and `stats.rs`).
- The server supports its current version `N` and at least `N − 1` (version 4 keeps serving 2 as well: it costs
  nothing). Any other value → `426 unsupported_protocol` ("Update Workdesk to keep syncing."). Clients show that
  message and stop syncing until updated.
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
    count only those (see [`GET /pull`](#get-pullsinceseqlimitnworkspaceid)). Records of newer entities are never sent to that
    client, and its cursor can move past them; it gets them by pulling again from 0 once updated (`pull_protocol`,
    see [Local schema](#local-schema)).
  - A rejected push returns the stored version of the pushed record, so its entity is one the request's version
    knows; it needs no filter.

| Version | Change |
|---|---|
| 1 | First version (Workdesk 0.1.0). |
| 2 | Entity notes (Workdesk 0.1.1). A version-1 client is served without it. |
| 3 | [Projects](#projects-v1projects-bearer) (shared boards, `GET /pull?workspace=`) and [per-field merge](#fields-and-conflicts) (record `fields`, push outcomes `merged` and `refused`); task start and due dates; entities `board_task_updates`, `board_fields` and `board_field_values` (task timelines and custom fields). A version-2 client sees its personal workspace only and is merged as described in [Version-2 requests](#version-2-requests). Version 1 is no longer served (`426`). |
| 4 | [Roles](#roles) (Workdesk 1.3): `manager` (was `editor`) and `developer`, who pulls only the tasks assigned to it (other records come `hidden`) and is refused other changes (`refused` reasons `forbidden` and `not_visible`); [member people](#member-people); an invitation's `role`, its [email](#invitation-emails) (`locale`, `emailed`) and `PATCH /v1/projects/{id}/members/{user_id}`. No new entity. A version-3 client sees `editor` for both roles and is served as before, except that a developer's version-3 request for its project is `426`. |
| 5 | Entities `drawings` and `drawing_elements` (Workdesk 1.4, the Drawings module), personal workspace only. A version-4 client is served without them. [Notifications](#notifications-v1notifications-bearer): `GET /v1/notifications`, the events the server records when someone assigns you a task, changes your role or removes you from a project. |

## Errors

Every non-2xx response under `/v1/` has this body:

```json
{ "error": { "code": "validation", "message": "records[3].hlc is not a valid HLC.", "fields": { "records[3].hlc": "…" } } }
```

`fields` is present only for `validation`. `message` is a sentence a user can read; it never contains a token,
an internal error or SQL.

| HTTP | code | when |
|---|---|---|
| 400 | `validation` | bad input: malformed JSON, unknown entity (or one newer than the request's version), a `workspace_id` other than the account's in a version-2 push, bad HLC or field stamp, more than 500 records, bad query parameters, a project request outside the [limits](#limits), an [avatar](#avatars) that is not a PNG, JPEG or WebP `data:` URL of at most 32 KB |
| 401 | `unauthorized` | missing / malformed / expired access token, or its session was revoked |
| 401 | `invalid_token` | unknown, expired or revoked refresh token; unknown / used / expired Google exchange code; PKCE verifier mismatch |
| 401 | `token_reused` | an already-rotated refresh token was presented; the whole session is revoked |
| 403 | `forbidden` | a project action only the project's owner may take (invite, cancel an invite, remove a member, delete the project) |
| 404 | `not_found` | unknown route; Google endpoints when Google is not configured; a project that does not exist **or** that the caller is not a member of (the two are not told apart); no invitation for the caller |
| 405 | `method_not_allowed` | known route, wrong method |
| 409 | `conflict` | a project id already used by another account (or equal to an account's workspace id); inviting someone who is already a member |
| 413 | `payload_too_large` | request body over 5 MiB |
| 426 | `unsupported_protocol` | `Workdesk-Protocol` outside `[N − 1, N]` |
| 429 | `rate_limited` | too many requests (`Retry-After` header, seconds) |
| 500 | `internal` | anything else (nothing internal leaked) |

## Objects

```jsonc
// User. workspace_id (the personal workspace) is issued by the server when the account is created: one per account.
// Projects are further workspaces, see Projects. avatar: the account's avatar as a data: URL, "" = none;
// avatar_custom: whether it is one the account uploaded (else it is its Google picture). See Avatars.
{ "id": "uuid", "email": "a@gmail.com", "name": "Ada", "workspace_id": "uuid", "created_at": 1731340800000,
  "avatar": "data:image/jpeg;base64,/9j/4AAQ…", "avatar_custom": false }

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

There is no email/password sign-in; the only sign-in is Google. The only email the server sends is an invitation (version 4, see [Invitation emails](#invitation-emails)).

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

### Account endpoints (`/v1/me/*`)

| Method & path | Auth | Input | Response |
|---|---|---|---|
| `PUT /v1/me/avatar` | Bearer | `{"avatar": "data:image/png;base64,…"}` | `200 {"user": User}`: the account's avatar is now this picture, instead of its Google picture. The picture must be PNG, JPEG or WebP (`data:image/png`, `data:image/jpeg`, `data:image/webp`; the prefix in any case), standard base64 with padding and nothing else after `base64,`, at most **32 KB** (32,768 bytes) decoded, and its bytes must be of the type it names; `400 validation` naming `avatar` otherwise. |
| `DELETE /v1/me/avatar` | Bearer | – | `200 {"user": User}`: the uploaded avatar is removed; the account shows its Google picture again (or none). |

Both bring the account's member people in line before they answer (see [Avatars](#avatars)); a repeat changes
nothing.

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
     2 minutes, single use. The account's picture (the ID token's optional `picture` claim) is fetched afterwards, on
     the side: the sign-in never waits for it and never fails because of it (see [Avatars](#avatars)).
   - Failure: redirects to `redirect_uri?error=<access_denied | email_not_verified | provider_error>&state=<app state>`.
4. The app checks that `state` equals its own (else it ignores the request and keeps waiting), answers the browser
   with a small "You can close this tab" page, and calls `POST /google/exchange` with the code and its
   `code_verifier`.

`start`, `callback`, `exchange` and `refresh` are rate limited per client IP (see [Limits](#limits)).

## Projects (`/v1/projects/*`, Bearer)

Since version 3. Every account has its **personal workspace** (`User.workspace_id`): private, never shared, and the
only one a version-2 client knows. A **project** is another workspace (its own board: columns, types, people,
tasks, trash) that its owner can share with other accounts. Notes belong to the personal workspace only.

- A project's id **is** its `workspace_id`: a UUID the owner's client creates (so a project can be made offline) and
  registers with `POST /v1/projects`, written in lowercase with hyphens (`400 validation` otherwise, at registration
  and in `?workspace=`; a pushed record naming another spelling is `refused`). Its records are the same entities as a personal board's (`workspaces`,
  `people`, `board_columns`, `board_task_types`, `board_tasks`; never `notes`), carry `workspace_id` = the project id,
  and are stored **once per project**, not per member.
- Roles: `owner` (the account that registered it; exactly one), `manager` and `developer` (see [Roles](#roles); before
  version 4 everyone who joined was an `editor`, now a manager). Only the owner invites, cancels invitations, gives
  roles, removes members and deletes the project. A manager or a developer may leave.
- Invitations are by **email address**, with the role joining gives. The server emails the address a link to the
  project when it is set up for it ([Invitation emails](#invitation-emails)), and the invitation waits until an
  account whose current email (the Google account's verified address, updated at each sign-in) equals the invited
  address asks for its projects; that account then joins or declines. Joining makes the account a member **by its
  user id**: if the address later passes to someone else, membership does not follow it (only invitations still
  pending do).
- Members see each other's name and email, and the pending invitations of their projects.
- Version-2 requests know no projects: every `/v1/projects` route answers them `404 not_found`.

### Objects

```jsonc
// Project, as the caller sees it.
{
  "id": "uuid",                 // = the project's workspace_id
  "name": "Website",            // the name of its workspaces record (the name given at registration until then)
  "role": "owner",              // the caller's role: "owner" | "manager" | "developer" (version 3: "editor" for both)
  "owner_id": "uuid",
  "members": [                  // the owner first, then by joined_at
    { "user_id": "uuid", "name": "Ada", "email": "ada@example.com", "role": "owner", "joined_at": 1731340800000 }
  ],
  "invites": [ { "email": "bo@example.com", "invited_at": 1731340800000, "role": "developer" } ],   // pending, oldest first
  "created_at": 1731340800000
}

// Invitation addressed to the caller.
{ "project_id": "uuid", "project_name": "Website",
  "invited_by": { "name": "Ada", "email": "ada@example.com" }, "invited_at": 1731340800000, "role": "manager" }
```

Email addresses are compared trimmed and lowercased; an invited address is 3–254 characters with one `@` that is
neither first nor last, and no whitespace or control characters. A project name is 1–100 characters after trimming.

### Endpoints

| Method & path | Who | Input | Response |
|---|---|---|---|
| `GET /` | any account | – | `200 {"projects": [Project], "invitations": [Invitation]}`: every project the caller is a member of (oldest first) and every pending invitation to the caller's email for a project it is not a member of. |
| `POST /` | any account | `{id, name}` | Registers a project owned by the caller. `201 {"project": Project}`; `200` with the same body when the caller already owns that id (idempotent; the name is left as it is); `409 conflict` when the id is another account's project or an account's workspace id; `400 validation` for an id that is not a UUID, a bad name, or more than the owner may own. |
| `DELETE /{id}` | owner | – | `204`. Deletes the project with its members, invitations and records, for everyone. |
| `POST /{id}/invites` | owner | `{email, role?, locale?}` | `201 {"invite": {email, invited_at, role}, "emailed": bool}`; `200` with the existing invite when already invited (given the `role` named, if any; its email goes out again); `409 conflict` when a member has that email; `400 validation` for a bad address or role, or a full project. `role`: `manager` (default) or `developer` (`editor` reads as `manager`). `locale`: the inviter's app language for the email (`en`, `vi`, `zh` or a tag such as `vi-VN`; English otherwise). `emailed`: an email is on its way (version 4). |
| `DELETE /{id}/invites/{email}` | owner | – | `204` (also when there was no such invitation). |
| `POST /{id}/join` | invited account | – | Joins with the invitation's role (its member person is stored, see [Member people](#member-people)) and removes the invitation: `200 {"project": Project}`. `200` when already a member; `404 not_found` when no invitation for the caller's email is pending. |
| `POST /{id}/decline` | invited account | – | `204`; removes the invitation for the caller's email (also when there was none). |
| `DELETE /{id}/members/{user_id}` | owner, or the member itself | – | `204`. The owner removes a member, or a member leaves. `400 validation` when the owner names itself (the owner deletes the project instead); `404 not_found` when that user is not a member. The member's person stays. |
| `PATCH /{id}/members/{user_id}` | owner (version 4) | `{role}` | `200 {"project": Project}`: the member is now a `manager` or a `developer`. When the role changes, every `board_tasks`, `board_task_updates` and `board_field_values` record of the project gets a new `server_seq`, so the member's next pull shows or hides them. `400 validation` for the owner itself or another role; `404 not_found` when that user is not a member, and for a version-3 request. |

A project the caller is not a member of answers `404 not_found` on every route above except `join` and `decline`,
which only need a pending invitation; a manager or developer calling an owner's route gets `403 forbidden`. Deleting an account
deletes the projects it owns and its memberships.

The server keeps the project's name for invitations: it is set at registration and follows every accepted change to
the project's `workspaces` record.

### Roles

Since version 4 (DECISIONS D100):

| Role | Pulls | May push |
|---|---|---|
| `owner` | every record of the project | every record; the only one to change the project's `workspaces` record |
| `manager` | every record of the project | every record except the project's `workspaces` record |
| `developer` | the project's `workspaces` record, `people`, `board_columns`, `board_task_types` and `board_fields`; the `board_tasks` whose `assignees` hold its [member person](#member-people) and the `board_task_updates` and `board_field_values` of those tasks; every purge record. Any other record comes **hidden**: `{entity, id, workspace_id, version, hlc, deleted, device_id, server_seq, updated_at, "data": null, "hidden": true}` without `fields` | a `board_tasks` record the server holds assigned to it (stored version), never deleting or purging it; a new task whose pushed `assignees` hold its person; `board_task_updates` and `board_field_values` of tasks assigned to it (by the stored version's and the pushed `task_id`). Nothing else |

What a developer may not push is answered without storing anything:

- the server holds a version the developer may see (a column, a task assigned to it it tried to delete) →
  **rejected** with that version, as for an owner-only record;
- the server holds the record but the developer may not see it (another task, or an update of one) → **refused**
  with `reason: "not_visible"`;
- the server holds no version (a new column, a task not assigned to it, an update of another task) → **refused** with
  `reason: "forbidden"`.

When a task's `assignees` change, its `board_task_updates` and `board_field_values` get new `server_seq`s, so a
developer who now sees the task pulls them (and one who no longer does gets them hidden). A role change re-numbers
every task record of the project the same way (see `PATCH /{id}/members/{user_id}`). A version-3 request of a
developer for its project — a pull of it, or a push naming it — is `426 unsupported_protocol`: such a client would not
understand hidden records. On the server, managers keep the stored role `editor` and developers are `editor` with
`project_members.developer`; a previous binary (a rollback) reads developers as managers.

### Member people

Every member has a `people` record in the project, so a task is assigned to a member by putting that person in its
`assignees`. Its id is **deterministic**: UUID v5 with the project id as namespace and `people/member/<user id>` as
name, which every client computes. The server writes it when the member joins (the owner: at registration; members
who joined before version 4: once, at the server's start), with the lowest stamp (`000000000000000-00000/server`,
version 0), like a project's `workspaces` record, so any change by a member wins. Its `name` is the account's name,
else its email address; when a live person of the project already has that name, "Name (address)". Its `avatar` is
the account's avatar (a `data:` URL, `""` = none; see [Avatars](#avatars)). A person someone removed stays removed, and
a member who leaves keeps their person (and the tasks assigned to it).

### Project people

A project's people are its members' people, and only the server writes them (Workdesk 1.5; no protocol bump: the
outcomes below are ones every version handles). Typing a free name to assign a task is a personal workspace's
feature only.

- A pushed `people` record of a project that the server does not hold (or holds purged) is **refused** with `reason:
  "forbidden"`, from any member, in versions 3 to 5 alike; nothing is stored. A version-4 or version-5 client (1.3, 1.4)
  removes the row as it does for a developer (or only marks it clean while a task still points at it); a version-3
  client (1.2) leaves it dirty, so it is pushed and refused again every cycle (and makes the client refresh its projects
  at once), visible on that device only. A person the server holds merges as before.
- A pushed `board_tasks` record of a project keeps in `assignees` only the ids of the project's **live** `people`
  records (not deleted, not purged), in their order; anything else (a free-text person, an unknown id, a value that
  is not a string; a value that is not a list becomes `[]`) is dropped from the stored result with a server stamp
  (see [Changes the server makes](#changes-the-server-makes)), so the push is `merged` and the client takes the list.
  The developer rules apply as before, and when the stored `assignees` change the task's updates and field values get
  new `server_seq`s (see [Roles](#roles)).
- At its start (once; idempotent), the server **deletes** every live person of a project that is not the member person
  of an account (a current member's or a former member's) — the free-text people clients created before — the way a
  client deletes a row (`deleted: true`; the record stays, so clients keep the assignee rows pointing at it), and
  every task of such a project keeps only the project's live people in its `assignees`. Each change has a server
  stamp and a new `server_seq`; a task whose assignees changed re-numbers its updates and field values. It logs
  counts only.

### Task numbers

Every `board_tasks` record has a `number` (an integer ≥ 1), from which clients make task codes such as `GBI-00011`
(Workdesk 1.5; a new key, no protocol bump). The server decides them, per stream (an account's personal workspace,
each project):

- A task's number is unique among all the tasks the stream ever held (trashed and purged ones included) and is never
  reused: the server keeps the number of every task id, also after a purge.
- Once the server has a number for a task id, that number **never changes**, whatever a client pushes later (a task
  created again after a purge gets it back).
- A client gives a task it creates a provisional number: the board's highest + 1, as that client sees it (a developer
  sees part of a project only, so its provisional numbers often collide). A new task **keeps** the pushed number when
  it is an integer from 1 to 999,999,999 that no task of the stream has; the push is then `accepted` as before.
  Otherwise — no `number` (a client that does not know the key), not such an integer, or taken — the task gets the
  stream's **highest number ever + 1**.
- A number the server puts in place of a pushed one carries a server stamp (see
  [Changes the server makes](#changes-the-server-makes)): the push is `merged` (version 2: `rejected`) and the client
  takes it. A number given to a version without the key (an older client's push) gets that version's own record stamp
  instead, so such a push is still `accepted` and nothing else of the record changes.
- Pushes into one stream are serialized (the account's row, or the project's, is locked for the push), so two pushes
  at the same moment never get the same number.
- At its start (idempotent), the server numbers every stored task that has none, or not the one it holds for it
  (written by a previous binary after a rollback), per stream: first the tasks whose valid number no other task holds
  keep it, then the others get the next numbers in the order of `created_at` (as a number) then id, after the stream's
  highest. Each change has a server stamp, newer than `000000000000000-00000/server` (clients number the tasks they
  hold at that lowest stamp, so the server's numbers win), and a new `server_seq`, so every client pulls the task
  again.

### Avatars

An account's avatar is the picture of its Google account, taken at each sign-in, or a picture its owner uploads
instead (Workdesk 1.5). Both are kept as `data:image/(png|jpeg|webp);base64,…` URLs; the avatar shown is the uploaded
one, else Google's. Every answer that holds the signed-in user (`User`: the Tokens of `google/exchange` and `refresh`,
`GET /v1/auth/me`, `PUT` / `DELETE /v1/me/avatar`) carries it in `avatar` (`""` = none) with `avatar_custom`.

- **Google picture.** After a sign-in the server fetches the ID token's `picture` claim on the side: only an `https`
  URL (default port, no user info) on a subdomain of `googleusercontent.com` — any other URL is never fetched — with
  its size option (the last path segment's `=…` suffix) set to `=s96-c` (a 96 px square), without following
  redirects, within 5 seconds, at most 64 KB, answered as `image/png`, `image/jpeg` or `image/webp` and holding such a
  picture. A sign-in without the claim clears the Google picture; one that can't be fetched keeps the previous one.
  The answer of that sign-in may still hold the previous avatar: a client that wants the new one reads
  `GET /v1/auth/me` a moment later (or takes it from its next refresh).
- **Uploaded picture.** `PUT /v1/me/avatar` / `DELETE /v1/me/avatar` (see
  [Account endpoints](#account-endpoints-v1me)).
- **Member people.** Whenever the avatar an account shows changes, the server writes it into the `avatar` key of the
  account's member person in every project it is a member of, with a server stamp (see
  [Changes the server makes](#changes-the-server-makes)) and a new `server_seq`, so every member pulls it. A member
  person created later gets it at creation. At its start (idempotent) the server brings every member person's
  `avatar` in line with its account's (a person without the key counts as having none).
- Logs never contain an address, a token, a picture URL or image data.

### Changes the server makes

The server changes some keys itself: a task's `number`, a project task's `assignees`, a member person's `avatar`, the
`deleted` of a free-text project person. Such a change carries a **server stamp**: `<the HLC right after the record's
stamp>/server` (the counter + 1; after counter 99999 the next millisecond at counter 0) — newer than every stamp the
record holds, so it wins over every version merged so far, and only one HLC later, so a purge or an edit made after
that version still wins. It becomes both the changed key's field stamp and the record's stamp (`hlc`, `device_id:
"server"`; no field stamp is ever newer than its record's). A client that pushed the record gets `merged` with the
result; merging it into its own row, it takes the server's value (newer stamp) and the server's record stamp, so the row
ends clean and nothing is pushed back.

### Invitation emails

Since version 4 (DECISIONS D99), a server with SMTP settings (`SMTP_HOST`, see the server's configuration) emails the
invited address when the owner invites it, and again when the owner invites it again. The email (HTML and text, in
the `locale` of the request) names the project, the inviter (name and address; replies go to them) and the role, and
links to `<PUBLIC_URL>/invite#<project id>`: the website's page that opens `workdesk://project/<project id>` in the
app, or goes on to the download section when no app takes the link. It is sent after the invitation is stored; a
failure is logged (without the address) and changes nothing else. Limits: 3 emails per address (then one every 6
hours), 20 per inviting account (then one every 30 minutes), 50 for the whole server (then one every 5 minutes); an
invitation over a limit is stored all the same, with `emailed: false`.

## Notifications (`/v1/notifications`, Bearer)

Since version 5. The server records an **event** when someone does something that concerns another account, so that
account's app can tell it. An event is recorded in the transaction of its change, so it exists exactly when the change
was stored, and never for what an account does to itself.

| `kind` | Recorded for | When |
|---|---|---|
| `task_assigned` | each member whose [member person](#member-people) a project task's `assignees` gain | a push stores a project's `board_tasks` record that is not deleted, whose `assignees` after the merge hold that person while the version stored before did not (a new task: none did); never for the account that pushed it |
| `role_changed` | the member | the owner changes the member's role (`PATCH /v1/projects/{id}/members/{user_id}`) and the role really changes |
| `removed_from_project` | the member | the owner removes the member (`DELETE /v1/projects/{id}/members/{user_id}`); leaving a project records nothing |

`GET /v1/notifications?after=<seq>&limit=<n>`: `after` defaults to 0 (an integer ≥ 0), `limit` to 200 (1–200);
anything else is `400 validation` naming the parameter. Returns the caller's events with `seq > after` from the last
30 days, ordered by `seq` ascending:

```json
{ "notifications": [ {
    "seq": 42, "kind": "task_assigned",
    "project_id": "uuid", "project_name": "Web",
    "task_id": "t1", "task_title": "Fix login",
    "role": null,
    "actor_name": "An",
    "created_at": 1764830000000
  } ],
  "has_more": false }
```

- `seq` comes from one sequence for all accounts, so an account's numbers have gaps. Events become visible in `seq`
  order (a transaction inserts its events last, under a lock held until it commits), so a client keeps the greatest
  `seq` it received as its cursor and asks with `after=<cursor>` until `has_more` is false; it never skips one.
- An event shows what was true when it was recorded: `project_name` (the project's name on the server), `actor_name`
  (who did it: the account's name, or its email address when it has none) and `task_title` (the task's `title` after
  the merge). `role` is the new role: `owner`, `manager` or `developer`. A field the kind does not use is `null`
  (`task_id` and `task_title` outside `task_assigned`, `role` outside `role_changed`). An event outlives its project:
  a removed member still lists it, and so does everyone after the project is deleted.
- Events are kept **30 days**: older ones are no longer listed, and the server deletes them. The server keeps no read
  state; what a client has shown or marked read stays on the device.
- Clients ignore kinds they do not know (a later version may add some). A server without this endpoint (before
  version 5) answers `404 not_found`; a client takes that as no notifications, not as a sync error.
- Like the `/v1/projects` routes, it answers a version-2 request `404 not_found`.

## Sync endpoints (`/v1/sync/*`, Bearer)

### Entities

The entity name is the client's table name. Allow-list, in **dependency order** (a record may only reference
records of entities listed before it), with the protocol version that introduced each entity:

| # | entity | since | `data` fields (besides the envelope) |
|---|---|---|---|
| 1 | `workspaces` | 1 | `name`, `created_at`, `updated_at`; since Workdesk 1.1 also `code` (a project's short code, `""` = none) and `icon` (`""`, `"emoji:<emoji>"` or a `data:image/…;base64,…` URL) |
| 2 | `people` | 1 | `name`, `created_at`, `updated_at`; since Workdesk 1.5 also `avatar` (`""` or a `data:image/(png\|jpeg\|webp);base64,…` URL; written by the server on a member's person, never by clients) |
| 3 | `board_columns` | 1 | `name`, `color`, `sort_key`, `created_at`, `updated_at`; since version 3 also `done` (integer 0/1: tasks in this column are finished, so they get no due-date reminders) |
| 4 | `board_task_types` | 1 | `name`, `color`, `sort_key`, `created_at`, `updated_at` |
| 5 | `board_tasks` | 1 | `column_id`, `title`, `type_id` (string or `null`), `source`, `description`, `sort_key`, `assignees` (array of person ids, in order), `created_at`, `updated_at`; since version 3 also `start_date`, `due_date` (a calendar date `"YYYY-MM-DD"` or `null`); since Workdesk 1.1 also `priority` (`"urgent"`, `"high"`, `"medium"`, `"low"` or `null`); since Workdesk 1.5 also `number` (the task's number on its board, an integer ≥ 1, or `null` = none yet), `source_detail` (Markdown), `created_by` (a display name, or `""`) and `created_by_person` (that person's id on the board, or `""`) |
| 6 | `notes` | 2 | `title`, `body` (Markdown text, up to about 1 MiB), `pinned` (integer 0/1), `created_at`, `updated_at` |
| 7 | `board_task_updates` | 3 | `task_id` (a `board_tasks` id of the same workspace), `at` (when it happened: milliseconds since the Unix epoch, UTC), `text`, `author` (a display name, or `""`), `created_at`, `updated_at`; since Workdesk 1.2 also `kind` (`""` = an update someone wrote, `"move"` = a column change the app recorded), `from_column` and `to_column` (a column change: the columns' names as they were then; `""` otherwise); since Workdesk 1.5 also `author_person` (the author's person id on the board, or `""`) |
| 8 | `board_fields` | 3 | `name`, `kind` (`text`, `number`, `select`, `multi_select`, `date`, `checkbox` or `url`; never changed after creation), `options` (for `select` / `multi_select`: an array of `{ "id", "name", "color" }`, else `[]`), `show_on_card` (integer 0/1), `sort_key`, `created_at`, `updated_at` |
| 9 | `board_field_values` | 3 | `task_id`, `field_id` (a `board_fields` id of the same workspace), `value` (see below), `created_at`, `updated_at` |
| 10 | `drawings` | 5 | `title`, `pinned` (integer 0/1), `created_at`, `updated_at` |
| 11 | `drawing_elements` | 5 | `drawing_id` (a `drawings` id of the same workspace), `kind` (`stroke`, `shape`, `connector` or `text`; never changed after creation), `shape` (a shape's outline or a stroke's tool, `""` otherwise), `sort_key`, `group_id` (`""` = none), `geometry`, `style` and `binding` (JSON objects, see below), `text`, `created_at`, `updated_at` |

- A task's **updates** (its timeline) are records of their own, not a list inside the task: two members adding an
  update at the same time both keep theirs, and editing one update never touches the others.
- **Custom fields** (`board_fields`) are a board's own task properties, as in Notion: every member of a project sees
  and edits the same ones. A task's value of a field is a record of its own, so two people filling in two fields of
  one task at once both keep theirs. Its id is **deterministic** — UUID v5 with the workspace id as namespace and
  `"board_field_values/<task_id>/<field_id>"` as name — so two devices that set the same field of the same task
  offline write the same record, and the later value wins. `value` by kind: `text` and `url` a string; `number` a
  finite JSON number; `select` an option id; `multi_select` an array of option ids; `date` `"YYYY-MM-DD"`;
  `checkbox` 0/1; for every kind `null` means empty. Clients ignore an option id the field no longer has. A
  trashed field hides its values, and restoring it shows them again; purging a field purges its values in the
  same transaction (each a purge record of its own, pushed like any other), and so does purging a task (its values
  and its updates). A client that applies a pulled purge of a field or task removes the children it holds without
  pushing anything: the device that purged pushed their purges. A value record whose id is not the deterministic id
  of its `task_id` and `field_id` is ignored, so each task has at most one value per field.
- Known limits, accepted for now:
  - `options` is a single key, so two devices editing a field's options at once keep one list.
  - Field names are unique per device only: two devices that create "Priority" offline make two fields.
  - An update or value written while another device purges its task stays on the server; clients keep it unapplied
    (its task is gone) and never show it.
- A column's **`done`** flag is 0 unless set. The default "Done" column is seeded with `done = 1`. Upgrading a
  database to protocol 3 sets `done = 1` on its columns named "Done" (trimmed, case-insensitive) without stamping,
  so the key sits at the record stamp and every device derives the same value.
- **Keys added without a protocol bump** (Workdesk 1.1, migration `0006_project_code_icon_priority.sql`): a project's
  `code` and `icon` and a task's `priority`. They are new keys of existing entities, so per
  [Versioning](#versioning) no version changes and the server stores them like any key: a client that does not know
  them ignores them, and its pushes (which lack them) keep their stored values. A copy of a record kept by such a
  client lacks them, yet its stamp may be newer than theirs. So the client that adds them gives their field stamps on
  the rows it already holds the **lowest** stamp, `"000000000000000-00000/server"` (its empty value there never wins
  over a value set anywhere), and pulls every workspace again from seq 0 once, which brings the values set
  meanwhile. Comparing versions, a key that holds its column default at that lowest stamp counts as missing, so the
  full pull makes nothing dirty. A project's code is unique among the boards of one database (checked by the client
  that sets it); a project joined from another account may bring a code the database already has. The code and the
  icon are owner-only like the name (they are the project's `workspaces` record).
- **Column changes on a task's timeline** (Workdesk 1.2, migration `0007_task_update_moves.sql`, same rules as the
  keys above, so no protocol bump): when a task moves to another column, the client that moves it adds a
  `board_task_updates` record with `kind` `"move"`, `from_column` and `to_column`, author `""` and the text
  `Moved from “A” to “B”.`, so a client that does not know the keys shows it as a plain update. Clients that know them
  show it apart (the task's status history) and never edit or delete it on its own; it goes with its task.
- **Drawings** (protocol 5, DECISIONS D103–D110) belong to the personal workspace only, like `notes`. Each element
  of a drawing is a record of its own and its properties are separate keys, so a move made on one device
  (`geometry`) and a text edit made on another (`text`) are both kept. `geometry` is `{"x","y","w","h","angle"}` for
  shapes and text, `{"points": [[x, y, pressure], …]}` for strokes and connectors; `style` holds palette roles
  (`stroke`: `ink`, `pencil`, `blue`, `green`, `red`, `orange`; `fill`: a highlighter role or `none`) and properties
  the app owns (width, dash, sloppiness, font, seed …); `binding` is `{}` except on connectors:
  `{"from": end, "to": end, "route": "straight" | "elbow"}`, an end being `{"element": id, "side": …}` or
  `{"point": [x, y]}` — the path is computed when drawn, never stored. An element's id is made by the client that
  creates it (UUID v4). Erasing an element sets `deleted` (an undo clears it); purging a drawing purges its elements
  in the same transaction, each a purge record of its own, and a client that applies a pulled purge of a drawing
  removes its elements without pushing anything. An element record whose drawing is missing waits in the inbox like
  a task update whose task is missing. Client limits (checked before storing, never at push time): `geometry` at
  most 128 KiB of JSON, `style` and `binding` 4 KiB, `text` 10 000 characters.
- **Task numbers, source detail, authors and pictures** (Workdesk 1.5, migration `0010_task_codes_authors_avatars.sql`,
  same rules as the keys above, so no protocol bump). A client numbers the task it creates (its board's highest
  number + 1, trashed tasks included) and the server keeps or replaces that number (Projects → Task numbers); the
  client numbers its existing tasks in creation order at the lowest stamp when it upgrades, so the server's numbers
  win. A task's code is its board's `code` and its number (`WEB-00011`; `#00011` when the board has none); it is not
  stored. `created_by` / `created_by_person` and an update's `author` / `author_person` name who did it: the signed-in
  account (and, on a project, its member's person), the AI app's name from the MCP server (`"Claude"`, `"Cursor"`…); a
  column change now has its author too. A member's person's `avatar` is the account's picture, written by the server (Projects → Avatars).
- **A project's tasks go to its members** (Workdesk 1.5): a client creates no person on a project and names only its
  members' people in a task's `assignees` (plus those the task already had); the server enforces it for every version
  (Projects → Project people).
- `board_task_assignees` is **not** an entity: a task's assignees travel inside the task's `data` as an ordered
  list of `people` ids and win or lose together with the task.
- Never synced: `app_settings`, `sync_state`, `sync_purged`, `sync_inbox`, `notifications`.
- A client skips records of entities it does not know. The server rejects unknown entities and entities newer than
  the request's version (`400 validation`), and never sends a client records of an entity newer than its version
  (see [Versioning](#versioning)). So the server is updated before clients that send a new entity.

### Record

```jsonc
// As pushed by a client
{
  "entity": "board_tasks",
  "id": "uuid",                       // ≤ 64 chars
  "workspace_id": "uuid",             // the account's workspace_id, or (version 3) a project the account is a member of
  "data": { /* fields above */ },     // null = purged (deleted for good)
  "fields": {                         // version 3: the stamp of each data key and of "deleted" (see below)
    "title": "001731340800000-00007/0190a5d0-…",
    "deleted": "001731340700000-00002/0190a5d0-…"
  },
  "version": 3,                       // integer ≥ 0, informational (edit counter)
  "hlc": "001731340800000-00007",
  "deleted": false,                   // soft delete (the trash for tasks); true when data is null
  "device_id": "uuid"                 // the device that made this version, ≤ 64 chars
}
// As returned by the server (pull, merged, rejected): the same fields plus
{ "server_seq": 42, "updated_at": 1731340800000 }   // updated_at = when the server stored it
```

The server treats `data` as an opaque JSON object: it only checks that it is an object or `null`, and merges it key
by key (top level only, see [Fields and conflicts](#fields-and-conflicts)); a value that is itself an object or
array is one field. JSONB cannot hold U+0000: clients send NUL characters inside strings as U+FFFD and the server
replaces any that remain. NUL in an envelope field is `400 validation`. For entity `workspaces` the `id` must equal
the record's `workspace_id`. Entities `notes`, `drawings` and `drawing_elements` belong to the personal workspace
only: such a record with a project's `workspace_id` is `400 validation` (`records[i].entity`).

`fields` is sent by version-3 clients and returned to version-3 requests only: a version-2 request never sends it
and never receives it.

### Fields and conflicts

**HLC.** Hybrid logical clock string `"{wall_ms:015}-{counter:05}"` (15-digit zero-padded milliseconds, `-`, 5-digit
zero-padded counter), e.g. `001731340800000-00007`. Fixed width ⇒ **string comparison = clock order**. The server
checks the format (`^\d{15}-\d{5}$`). A record's **stamp** is its pair `(hlc, device_id)`; two stamps are compared by
`hlc`, then by `device_id` (string comparison).

**Field stamps.** A field stamp is the string `"<hlc>/<device_id>"`: the HLC of the change that last set that field,
`/`, the device that made it. The HLC part has a fixed width, so comparing two field stamps as strings (byte-wise)
compares their `(hlc, device_id)` pairs. `fields` maps keys to field stamps: the keys of `data`, and `"deleted"` for
the envelope's soft-delete flag (no entity has a `data` key of that name).

- A key of `data` (or `deleted`) that `fields` does not name has the **record's** stamp `"<hlc>/<device_id>"`. A
  record without `fields` — every version-2 record — therefore has every field at its record stamp.
- No field stamp is greater than its record's stamp. The server checks each stamp (`^\d{15}-\d{5}/` followed by 1–64
  characters without NUL; at most the record's stamp; keys only of `data` or `deleted`): `400 validation` naming
  `records[i].fields.<key>` (or `records[i].fields` when it is not an object of strings) otherwise.
- Whoever keeps a version whose `fields` lacks keys (the server when it stores one, a client when it writes one)
  writes those keys' stamps out (the record's stamp) before anything can change the record's stamp. The server
  stores and returns `fields` complete.

**Merging** two versions *A* and *B* of a record that both have `data` (neither is a purge). For every key of either
`data`, and for `deleted`:

- the version with the greater stamp for that key wins it: its value and its stamp. A version whose `data` lacks the
  key has no stamp for it and loses. Equal stamps are the same change, so their values should be equal; where they
  are not (a client could not keep the value as it is, e.g. an assignee whose person it does not have), **the
  server's value stands**: the server keeps its stored version on a tie, and a client merging a server record keeps
  the server's value;
- the result's `data`, `deleted` and `fields` are the winners'; the result's record stamp is the greater of the two
  record stamps, its `version` the greater of the two.

This merge is commutative and idempotent, and associative among versions that have `data`: the server and every
client, merging the same versions in any order, end with the same record. (With a purge in between it is not
associative — a version that beats a purge is kept whole, while merged straight into an older version it keeps that
version's newer fields — but the copies still converge: a client whose merge differs from the server's record keeps
its row dirty and pushes it, and the server's merge of the two is the result everywhere.) Two people who change different fields of a task at the same time both keep
their change (one edits the description while the other drags the task to another column); when they change the
same field, the later change wins (**last writer wins, per field**). A task's `assignees` list is one field; moving a
task sets `column_id` and `sort_key` in one change, so they stay together.

**Purges** stay whole-record. A purge (`data: null`) and a version with `data` are compared by record stamp and the
greater wins whole; a version with `data` that beats a stored purge is stored as it is. Of two purges the greater
stamp wins. On equal record stamps the server's version stands, as above.

### `POST /push`

Body `{"records": [Record]}`, at most 500 records (`400 validation` otherwise) and at most 5 MiB (`413`). All records
are validated before anything is stored; one invalid record rejects the whole request with `400 validation` naming
it in `fields`. A record of an entity newer than the request's version is invalid like an unknown entity
(`records[i].entity`).

A record's `workspace_id` is the account's workspace or, in version 3, a project. Pushes are serialized per
workspace: a push locks the account (when it holds personal records), then each project it writes to, in project id
order, before drawing sequence numbers. So a pull of one workspace can never skip a sequence number that becomes
visible later.

For each record, atomically per (workspace, entity, id), the server first decides whether the caller may write it:

- a `workspace_id` that is neither the account's nor a project the caller is a member of now → **refused**
  (`reason: "not_member"`); nothing is stored;
- a project's `workspaces` record pushed by a manager or a developer, or one that sets `deleted` or is a purge
  (whoever pushes it; a project is deleted with `DELETE /v1/projects/{id}`) → **rejected**; nothing is stored.
  Registration stores that record (see below), so there is always one to return;
- a record a developer may not write (version 4, see [Roles](#roles)) → **rejected** with the stored version it may
  see, or **refused** with `reason: "not_visible"` or `"forbidden"`; nothing is stored;
- a `people` record of a project that the server does not hold (or holds purged), whoever pushes it → **refused** with
  `reason: "forbidden"` (see [Project people](#project-people)); nothing is stored.

Otherwise it stores the pushed version when there is none, else the [merge](#fields-and-conflicts) of the stored and
the pushed version — for a task, with the server's [number](#task-numbers) and, in a project, only the project's live
people in `assignees` ([Project people](#project-people)), each [change the server makes](#changes-the-server-makes)
with a server stamp. Whenever the stored version changes it gets a new, strictly increasing `server_seq`. Then:

- **accepted** `{entity, id, server_seq}`: the stored result has the pushed record stamp and, for every key the push
  names (in `data`, and `deleted`), the pushed value and stamp — the pushed version won everything it sent. An
  idempotent retry is accepted with the stored `server_seq` (no new number). Keys the push does not name (fields
  added by a newer client) keep their stored value and stamp.
- **merged** `{entity, id, server_record}`: anything else — some or all of the stored version won. The client
  applies `server_record` like a pulled record (by the same merge), so it ends with the server's result.
- **rejected** `{entity, id, server_record}`: the change is not allowed (above); `server_record` is the stored
  version. The client **replaces** its row with it as it is, without merging (its own stamps are newer and would win
  again).
- **refused** `{entity, id, workspace_id, reason}`: the client refreshes its projects; when the project is gone it
  removes it (see [Projects on the client](#projects-on-the-client)). For `not_member` it leaves the row as it is; for
  `forbidden` and `not_visible` (version 4) it removes the row (see *A developer's device*).

```json
{ "accepted": [{"entity": "board_tasks", "id": "…", "server_seq": 43}],
  "merged":   [{"entity": "board_tasks", "id": "…", "server_record": { "…": "Record with server_seq" }}],
  "rejected": [{"entity": "workspaces", "id": "…", "server_record": { "…": "Record with server_seq" }}],
  "refused":  [{"entity": "board_tasks", "id": "…", "workspace_id": "…", "reason": "not_member"}] }
```

`POST /v1/projects` stores the project's `workspaces` record `{name, created_at, updated_at}` with the lowest stamp
(`000000000000000-00000`, device id `server`, version 0), so every project's pull starts with its name and any
change by the owner wins over it.

#### Version-2 requests

A version-2 request pushes and pulls the personal workspace only: a pushed record with any other `workspace_id` is
`400 validation` (`records[i].workspace_id`), as before. Its records have no `fields` (every field at the record
stamp) and are merged like any other. Its response has `accepted` and `rejected` only: **accepted** when the result's
record stamp is the pushed one (it then won every key it sent, as a version-2 client expects), **rejected** with the
stored result otherwise. A version-2 client applies a rejection by record stamp, and the result's stamp is greater
than its own, so it takes the result whole. Its pulls return records without `fields`.

### `GET /pull?since=<seq>&limit=<n>&workspace=<id>`

`workspace` (version 3) chooses the stream: absent, or the account's workspace id → the personal workspace; a
project id → that project's records, `404 not_found` when the caller is not a member of it (or there is no such
project). A version-2 request always pulls the personal workspace. The client keeps one cursor per workspace;
`server_seq` comes from one global sequence, so the numbers of one workspace have gaps.

`since` defaults to 0, `limit` defaults to 500 (1–500). Returns the workspace's records with `server_seq > since` of
the entities the request's version knows (see [Entities](#entities)), ordered by `server_seq` ascending (including
the caller's own pushes and tombstones):

```json
{ "records": [Record], "next_seq": 42, "has_more": false }
```

A developer's pull of its project sends what it may not see as hidden records (see [Roles](#roles)); they count
like any record (in `limit`, `has_more`, `next_seq`) but carry no `data`, so they count nothing towards the size budget
below.

`next_seq` = `server_seq` of the last returned record, or `since` when none. `has_more` = more records **of those
entities** follow. Records of newer entities are left out by the query itself: they neither take a place in `limit`
nor make `has_more` true, and `next_seq` can be greater than some of their `server_seq`s. Version 3 and version 2 see
every entity. Clients pull until `has_more` is false. Records reference each other across pages (a task can come
before the column it is in); see *Applying a pull*.

A page also stops at about **4 MiB** of record `data` (counted as the JSON text the server stores), so that a page
of big notes (each up to 1 MiB) stays about the size of a push batch instead of 500 MiB: it can hold fewer than
`limit` records while `has_more` is true. A page always holds at least one record, so a single record larger than the budget comes alone.
Clients must not take a short page for the end; only `has_more` says that.

### Isolation

Personal records are stored under the user id taken from the access token (primary key `(user_id, entity, id)`);
project records under their project (primary key `(project_id, entity, id)`). A push or pull reaches only the
caller's personal workspace and the projects it is a member of **at that moment** — membership is checked on every
request, so a member removed a moment ago is refused at once. The same `id` in two workspaces is two records. No
endpoint takes a user id that selects whose personal data is read.

## Limits

| What | Limit |
|---|---|
| Request body | 5 MiB (`413`) |
| Records per push / per pull page | 500 |
| Record `data` per pull page | about 4 MiB, at least one record (see [`GET /pull`](#get-pullsinceseqlimitnworkspaceid)) |
| Projects an account owns | 100 (`400 validation` on `POST /v1/projects`) |
| Members and pending invitations of a project, together | 50 (`400 validation` on `POST /v1/projects/{id}/invites`) |
| Project name | 1–100 characters after trimming |
| Uploaded avatar | 32 KB decoded, PNG / JPEG / WebP (`400 validation` on `PUT /v1/me/avatar`) |
| Google picture kept | 64 KB, PNG / JPEG / WebP, fetched within 5 s (else the previous one stays) |
| A task's proposed `number` | an integer from 1 to 999,999,999 (else the server gives the next one) |
| Events per `GET /v1/notifications` page | 200 |
| Events kept | 30 days (see [Notifications](#notifications-v1notifications-bearer)) |
| `GET /v1/auth/google/start`, `GET /v1/auth/google/callback` | 20 per minute per client IP |
| `POST /v1/auth/google/exchange` | 10 per minute per client IP |
| `POST /v1/auth/refresh` | 30 per minute per client IP |

Each row is its own bucket (`start` and `callback` are counted separately). `429 rate_limited` carries
`Retry-After` (seconds) and has the JSON error body, also on the browser routes. Behind a reverse proxy the client IP is taken from
`X-Forwarded-For` / `X-Real-IP` only when the server is told to trust them (`TRUST_PROXY=true`).

## Other routes

- `GET /healthz` (and `HEAD`) → `200 {"status":"ok","protocol":4}` when the database answers, else
  `503 {"status":"unavailable","protocol":4}` (`protocol` = the server's current version). Not versioned (no `426`).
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

Migration `0003_sync.sql`; `notes` gets the same columns and triggers in the migration that creates it; migration
`0005_projects.sql` adds field stamps and projects (version 3); migration `0006_project_code_icon_priority.sql`
adds `workspaces.code`, `workspaces.icon` and `board_tasks.priority`, migration `0007_task_update_moves.sql`
adds `board_task_updates.kind`, `from_column` and `to_column`, migration `0008_drawings.sql` adds `drawings` and
`drawing_elements` (version 5), migration `0009_notifications.sql` adds the local `notifications` table (version 5),
and migration `0010_task_codes_authors_avatars.sql` adds `people.avatar`, `board_tasks.number` (with an index on the
workspace and number), `source_detail`, `created_by`, `created_by_person` and `board_task_updates.author_person` (see
[Entities](#entities)).

- Synced tables (`workspaces`, `people`, `board_columns`, `board_task_types`, `board_tasks`, `notes`, and those added
  later: `board_task_updates`, `board_fields`, `board_field_values`, `drawings`, `drawing_elements`) have five more
  columns: `hlc TEXT` (`''` = never stamped), `dirty INTEGER` (1 = must be pushed), `version INTEGER`,
  `device_id TEXT`, and `field_hlcs TEXT`: a JSON object of [field stamps](#fields-and-conflicts) by wire key
  (`data` keys and `deleted`; a task's `assignees` included). `''` or a key it lacks = the row's own stamp
  `"<hlc>/<device_id>"`, exactly as on the wire.
- `sync_state(key, value)`: per-database bookkeeping — `device_id` (created by the migration),
  `account_workspace_id` (marks an account database and its **personal** workspace), `last_pulled_seq` (the personal
  workspace's pull cursor), `pull_protocol`, `last_sync_at`, `first_pull_done`, `pending_import`, `invitations` (the
  last list of [invitations](#projects-v1projects-bearer) to this account, JSON, so the app shows them offline).
- `projects(workspace_id, role, owner_id, members, invites, registered, last_pulled_seq)`: one row per project this
  database holds (account databases only; never synced). `members` and `invites` are the server's lists (JSON,
  wire field names), `registered` = 1 once `POST /v1/projects` (or `GET /v1/projects`) has confirmed it on the
  server, `last_pulled_seq` = that project's pull cursor. The project's name is its `workspaces` row.
- `app_settings` key `board.project`: the project the app shows (a workspace id); missing or unknown = the personal
  workspace. The MCP server reads it, so Claude works on the board the user is looking at unless told otherwise.
- `pull_protocol` = the protocol version the pull cursor was built with (missing = 1). Before pulling, a client whose
  `pull_protocol` is lower than its `PROTOCOL_VERSION` sets `last_pulled_seq` to 0 and `pull_protocol` to its
  version in one transaction, then pulls as usual: the full pull is staged page by page like any other, so an
  interrupted one resumes from its staged cursor instead of starting over. A server filters newer entities for an
  older client, so that client's cursor may have moved past records it never received; re-applying known records
  changes nothing (a merge with a version already merged is a no-op). This full pull is not a *first pull*:
  `first_pull_done` is left as it is.
- `notifications(seq, kind, project_id, project_name, task_id, task_title, role, actor_name, created_at, read_at,
  notified_at)`: the [notification](#notifications-v1notifications-bearer) events fetched for this account (account
  databases only; never synced, so read marks are per device). `sync_state.notifications_cursor` = the greatest
  `seq` fetched (missing = never fetched); `sync_state.notifications_since` = the local time (ms) of the first fetch,
  which tells history from news. Events of an unknown `kind` are skipped; events older than 30 days, and all
  but the newest 300, are deleted.
- `sync_purged(entity, id, workspace_id, hlc, version, device_id)`: rows deleted for good locally, waiting to be
  pushed as `data: null` records.
- `sync_inbox(server_seq, entity, id, record)`: pulled records waiting to be applied (see below). `server_seq` comes
  from one global sequence, so records of every workspace share it.
- **Stamping is done by SQLite triggers**, so every writer (app, MCP server, a future one) is synced without code of
  its own:
  - insert → `hlc = wd_sync_hlc(NULL)`, `dirty = 1`, `device_id` = this database's device id, `field_hlcs = ''`
    (every field at the insert's stamp); clears a pending purge of the same id;
  - update (when the statement did not set `hlc` itself) → `hlc = wd_sync_hlc(OLD.hlc)`, `dirty = 1`, `device_id`,
    `version + 1`, and in `field_hlcs`: first every key it lacks is written out with the row's **previous** stamp,
    then every column whose value changed (`OLD.x IS NOT NEW.x`, `deleted` included) gets the new stamp. A field the
    statement did not change keeps its stamp, so a later merge can tell which fields this device changed;
  - delete → a row in `sync_purged` with `hlc = wd_sync_hlc(OLD.hlc)`;
  - insert / update / delete on `board_task_assignees` → the task is stamped as updated and its `assignees` key gets
    the new stamp.
  - Nothing is stamped while `wd_sync_suppressed()` returns 1 (the sync engine applying remote data on its own
    connection, or removing a project).
- SQL functions every connection registers before migrations run:
  - `wd_sync_hlc(prev)` — the next HLC of a **process-wide** clock, after first observing `prev` (the row's old HLC)
    when it is valid. The new value is therefore always greater than the row's previous one, even when another
    process (the MCP server) wrote it last.
  - `wd_sync_suppressed()` — `1` while this connection's sync engine applies remote data, else `0`.
  - the function the update triggers use to write `field_hlcs` (previous map, previous row stamp, new row stamp, and
    a `(key, changed)` pair per column).
- On open, the clock observes the largest HLC in the database (rows, `sync_purged`).
- Row ids are unique across all workspaces of a database (the tables' primary key is `id`). A pulled record whose id
  already belongs to a row of **another** workspace is skipped with a warning, never merged into it.

## Account databases and the default board

This section is about the **personal** workspace; a project is seeded by the device that creates it (see
[Projects on the client](#projects-on-the-client)).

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
- drawings are copied like notes, with their own ids (trash included), and each copied drawing brings all its
  elements (erased ones too, still erased). A drawing the account already has keeps its own elements; one it deleted
  for good is left out with its elements; a live drawing counts as data for the question above;
- the copy is ordinary writes in one transaction (stamped and pushed by the triggers); the local database is not
  changed.

## Projects on the client

A project is a workspace row of the **account** database, beside the personal one, with a row in `projects`. The
local profile has no projects: creating one needs a signed-in account (a project lives on the server so that it can
be shared), and the error says so. Notes always belong to the personal workspace.

- **Create** (owner; works offline): one transaction inserts the `workspaces` row (name, stamped as usual), seeds the
  default columns and types (`DEFAULT_COLUMNS`, `DEFAULT_TYPES`, random ids: only this device creates them) and
  inserts the `projects` row (`role = 'owner'`, `owner_id` = the account's user id, `members` = the owner alone,
  `registered = 0`). Its rows are pushed once it is registered.
- **Refresh** (start of every cycle, see below): `GET /v1/projects`. On success, in one transaction:
  - every listed project gets its `projects` row (role, owner, members, invites, `registered = 1`), except one deleted
    here before its registration was confirmed (see *Delete before registration*); a listed project
    with no `workspaces` row here (joined on another device, or created on another device of the owner) gets a
    **placeholder** row like the personal one (the server's name, HLC zero, not dirty) and cursor 0, and the pull
    of this cycle fetches the rest;
  - a project with `registered = 1` that is **not** listed (deleted by its owner, or this account left or was
    removed) is **removed**: all its rows (tasks and their assignees, columns, types, people, the `workspaces` row),
    its `sync_purged` and `sync_inbox` entries and its `projects` row are deleted with stamping suppressed, so
    nothing is pushed for them. Unpushed edits in it are lost with it; the app says so before an editor leaves;
  - `sync_state.invitations` = the listed invitations.
  
  A project with `registered = 0` is then registered (`POST /v1/projects {id, name}`; `200`/`201` → `registered = 1`).
  A failed refresh or registration changes nothing and the cycle goes on with the projects it already knows.
- **Delete before registration** (owner; works offline): a project with `registered = 0` is removed at once like a
  project gone from the account (nothing is pushed), in a transaction that checks `registered = 0` again and adds its
  id to `sync_state.deleted_projects`. The server may have it all the same (the registration went through but its
  answer was lost, or a cycle was registering it meanwhile). Such a project never comes back: a refresh that lists it
  writes nothing for it, and the answer of a registration that raced the deletion writes nothing either. The engine
  then sends `DELETE /v1/projects/{id}` when the server lists the project as this account's (role `owner`), or right
  after that registration answer. The id is forgotten once the server answers the `DELETE` (`404` included) or a
  successful refresh does not list it; any other failure keeps it for the next cycle. (Left open: a registration
  request the server processes only after a later refresh — the client gave up on it long before — brings the
  project back as an empty project of this account.) A registered project is deleted on the server by the app (see
  *Member actions*).
- **Owner-only changes**: on a manager's or developer's device, core refuses to rename or delete the project, to
  change its `workspaces` row in any other way, and to manage members, with an error that names the owner. The server
  enforces the same (`rejected`, `403`).
- **A developer's device** (version 4, see [Roles](#roles)): core refuses, with an error that says who can, to create,
  change or delete columns, task types, custom fields or people (assigning a task to a name that is not a person yet
  creates one, so that is refused too), to delete, purge or empty the trash of tasks, and to move a task to or from
  that project. A task it creates is assigned to its member person too (the project's `Project.personId`; computed from
  the signed-in account's user id), or it would be refused. A pulled **hidden** record removes the local row with what
  hangs on it (a task's assignee rows, updates and field values), and a pending purge of it, with stamping
  suppressed: nothing is pushed and nothing is remembered as purged, so the row comes back when it is visible again. A
  push answer `refused` with `forbidden` or `not_visible` removes the row the same way (a row something still points
  at, such as a column with tasks, is only marked clean). Other `refused` reasons leave the row as it is.
- **Member actions** (invite, cancel an invite, remove a member, leave, delete the project, join, decline) are API
  calls made by the app, not records; each is followed by a sync cycle, which refreshes the projects and removes
  what must go. They need the network; offline they fail with `offline` and change nothing.
- **Moving a task to another project** (any two workspaces of the database, personal included): a new task with a new
  id in the target — same title, source, description; the column with the same name (trimmed, case-insensitive),
  else the target's default column, at the top; the type with the same name, else a new type of that name and colour
  in the target; assignees by name (unknown names create people, as everywhere); start and due dates; each update
  copied with a new id (same `at`, `text`, `author`); custom field values to the target's field of the same name and
  kind (created when missing, with its options), select options matched by name (added when missing); a value is
  dropped when the target's field of that name has another kind or the target already has 50 fields, an option when
  the field already has 100 — and the original goes to its board's trash, in one transaction. A new id is used because a row's id is unique across the database.
- **The current project** (`app_settings` `board.project`) falls back to the personal workspace when it names a
  project that is gone.

## Sync cycle

A sync engine is bound to one account database **and** that account's session. It refuses to run (error
`wrong_account`) when the database's personal workspace id is not the workspace id it was given, or when its session
belongs to another account: the session's user (when the transport knows it) must have the database's workspace id
as its `workspace_id`, and the user id the database last synced as. The check runs before the first request of a
cycle, and again after each request that may have started the session (a transport may learn its account only from
a token refresh) — before anything is pushed, registered or written here — so a refusal moves no cursor and leaves
every change waiting. The engine is also stopped before the app switches profile, so one account's rows are never
pushed with another account's token.

One cycle (serialized per database; the engine uses **its own connection** to the active account database):

1. **Projects**: refresh and register (see [Projects on the client](#projects-on-the-client)).
2. **Push**: re-stamp rows whose `hlc` is not a valid HLC (their `field_hlcs` becomes `''`); collect dirty rows and `sync_purged` rows of the personal
   workspace and of every registered project (rows of an unregistered project wait), in HLC order; encode (`data` =
   the columns in the table above; a task's `assignees` read from `board_task_assignees` ordered by `position`;
   `fields` = the row's `field_hlcs` written out completely); send in batches of ≤ 500 records **and** under 4 MiB of
   JSON (the request limit is 5 MiB; a note body alone may be up to 1 MiB). Then, per outcome:
   - accepted → mark clean only if the row's `hlc` still equals the pushed one (edits made meanwhile stay dirty);
     accepted purge → delete its `sync_purged` row;
   - merged → the returned server record goes through *Apply* (it is staged in the inbox);
   - rejected → the row is replaced by the returned server record as it is (fields, stamps, `dirty = 0`), with
     stamping suppressed;
   - refused → nothing changes here; the next cycle's refresh removes the project if it is gone (the engine may run
     the refresh again at once).
3. **Pull**: the personal workspace from `sync_state.last_pulled_seq` (from 0 when `pull_protocol` is older than the
   client's version, see [Local schema](#local-schema)), then each registered project from its own
   `projects.last_pulled_seq` (`workspace=<id>`), page by page; each page is stored in `sync_inbox` together with its
   workspace's new cursor in one transaction (crash-safe resume). A project pull answered with `404` (no longer a
   member) is skipped; the next refresh removes the project.
4. **Apply** the whole inbox in **one transaction**, with stamping suppressed, sorted by entity dependency order then
   `server_seq`, using `PRAGMA defer_foreign_keys = ON`. For each record:
   - a record whose `workspace_id` is neither the personal workspace nor a project of this database, or whose id
     belongs to a row of another workspace, is dropped with a warning;
   - local row present, both with data → **merge** them ([Fields and conflicts](#fields-and-conflicts)) and write
     the result (values, `field_hlcs`, the greater record stamp, the greater `version`); for a task, replace its
     assignees when `assignees` came from the remote version (positions 0…n−1; ids that name no person of the
     task's workspace are skipped). The row is **dirty exactly when the result differs from the remote record** as
     this client can keep it (those skipped assignees left out): in the value or field stamp of any key of either,
     in `deleted` or its stamp, or in the record stamp. A key the remote version lacks (a version-2 record has no
     `due_date`) reads as that column's default at the remote's record stamp. So a clean row becomes dirty when the
     merge kept something of its own (a change the server has not seen, e.g. after a version that beat a purge
     replaced the server's record whole), and a dirty row becomes clean when the remote already has all of it. This
     does not loop: the server merges the pushed result with its stored version and gets the same result back, and
     merging that here gives a result equal to it;
   - a purge, or a local row that is a purge (`sync_purged` entry): compare record stamps; the greater wins whole
     (remote purge wins → delete the row; remote data wins over a local purge → write it and drop the
     `sync_purged` entry); equal → mark clean / drop the `sync_purged` entry;
   - no local row and no pending purge → write the record as it is (clean);
   - a record whose references are missing locally (a task's `column_id`, a non-null `type_id`; an update's
     `task_id`; a value's `task_id` and `field_id`) stays in the inbox for the next cycle instead of failing the
     transaction; a reference to a row of **another workspace** counts as missing (a reference must name a row of
     the record's own workspace). Everything else is removed from the inbox;
   - a remote purge of a row that local rows still reference (a column, type, person or workspace — nothing purges
     those today) is applied as a soft delete carrying the purge's version, so it can never fail the transaction.
5. **Repair**, for each workspace (personal and every project): when no live column is left (two devices deleted the
   last ones between them, each keeping one), the column deleted last (greatest `hlc`, then greatest id) is
   restored. Then live tasks whose column is deleted or missing move to the end of that workspace's default column.
   Both are ordinary, stamped writes, so every board always keeps a column and a task created on one device in a
   column deleted on another is never hidden.
6. Seed / import when this was the first successful pull of the personal workspace (see above).
7. **Notifications**: `GET /v1/notifications?after=<notifications_cursor>` (0 when missing), up to 5 pages per cycle
   while `has_more`; each page is stored with the new cursor in one transaction. The first fetch of a database
   records its time as `notifications_since`; an event created at or before it is history, stored as already
   announced, and read when it is more than a day older than that time. So a new device announces nothing it found
   waiting, however many pages or cycles the history takes. The first fetch records the cursor even when empty; a
   later empty page writes nothing. `404` (a server from
   before version 5) is an empty page; another failure other than a lost session or an outdated app is logged and
   the events wait for the next cycle.
8. `last_sync_at` — written to the database only when the cycle changed something, so an idle cycle does not move
   `data_version` and reload the UI every minute (the published status keeps the time in memory).

When a cycle wrote anything, the app's own connection sees `PRAGMA data_version` change and the existing
`workdesk://data-changed` event reloads the UI — the same path as changes made by the MCP server.

## Scheduler

- Runs a cycle at start, a few seconds (**3 s**) after the last local change, every **60 s** — every **15 s** while
  the database holds a project with another member, so a teammate's change shows up soon — and on "Sync now".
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
