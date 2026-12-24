# Deploying the sync server and the website

How `https://workdesk.thuongnm.info.vn` runs (the Workdesk sync server under `/v1/` and `/healthz`, the website
everywhere else), and how to update and restore it. The host is a Linux VPS (Ubuntu 24.04) that also serves other
sites with nginx, certbot and PostgreSQL 16; the Workdesk pieces are all named `workdesk` and nothing else on the host
is changed. Secrets live only on the host.

> **Status:** live since 3 December 2026: the sync server with Google sign-in on (protocol 3, for shared projects,
> per-field merge, task updates and custom fields, since 09:19 UTC; it still serves protocol 2) and the website. What
> was done, step by step, is in the [deployment records](#deployment-record-2026-12-03) at the end.

## Layout on the host

| What | Where |
|---|---|
| Binary | `/opt/workdesk/bin/workdesk-server` (previous one kept as `workdesk-server.previous` during an update) |
| Configuration and secrets | `/opt/workdesk/.env`: `root:root`, mode `600`, read by systemd only |
| Service | systemd unit `workdesk-server` (`/etc/systemd/system/workdesk-server.service`), user `workdesk`, sandboxed |
| Listens on | `127.0.0.1:8790` (loopback only) |
| Database | PostgreSQL database `workdesk`, owned by role `workdesk` (random password, in `.env`); `CONNECT` revoked from `PUBLIC`; Postgres stays on localhost |
| Website | `/var/www/workdesk-site/current`, a symlink to `releases/<stamp>/` (published from `site/`; the three newest releases are kept), `root:root` |
| Reverse proxy | nginx site `/etc/nginx/sites-available/workdesk` (+ symlink in `sites-enabled`): only `workdesk.thuongnm.info.vn`; `/v1/` and `/healthz` go to the server, everything else is the website (static files, strict CSP); port 80 redirects to HTTPS |
| Access log | `/var/log/nginx/workdesk.access.log`, paths only (the sign-in URLs carry one-time codes in their query) |
| Certificate | Let's Encrypt via `certbot certonly --webroot -w /var/www/workdesk-acme`, renewed by `certbot.timer`; the deploy hook `systemctl reload nginx` is stored in this certificate's renewal file only |
| Backups | `/etc/cron.d/workdesk-backup`: `pg_dump -Fc workdesk` at 03:20 to `/var/backups/workdesk/workdesk-YYYY-MM-DD.dump`, kept 14 days; plus `workdesk-predeploy-<stamp>.dump` taken by every server update. Folder `postgres:postgres` `700`, dumps mode `600` |

The files themselves are in [`deploy/`](deploy/): `systemd/workdesk-server.service`, `nginx/workdesk-http.conf`
(bootstrap, before the certificate exists), `nginx/workdesk.conf`, `cron/workdesk-backup` and `setup-host.sh`.

## First setup

Prerequisites: DNS `workdesk.thuongnm.info.vn` points at the host; nginx, certbot and PostgreSQL are installed.

```bash
scp -r deploy <host>:/root/workdesk-deploy
ssh <host> 'bash /root/workdesk-deploy/setup-host.sh'
scripts/deploy-server.sh <host>
scripts/deploy-site.sh <host>
```

`setup-host.sh` (idempotent, run as root on the host) first refuses to go on, changing nothing, when another program
already listens on port 8790 (checked with `ss -ltnp`). It then creates the system user, `/opt/workdesk`, the role and
database with a random password (the `CREATE ROLE` runs with statement logging switched off for its session, so the
password never reaches PostgreSQL's log), `/opt/workdesk/.env` with a random `JWT_SECRET` (generated on the host,
never printed), the systemd unit, `/var/www/workdesk-site`, the nginx site and certificate (`nginx -t` then
`systemctl reload nginx`; if the test fails it takes its own change out again) and the backup job. An existing file it
would replace is first copied next to itself as `<file>.bak.<timestamp>` (except its own bootstrap site). Running it
again after changing `deploy/nginx/workdesk.conf` is how the nginx site is updated. Migrations run when the server
starts.

### Google sign-in

In the Google Cloud Console:

- an OAuth client of type **Web application** with the authorized redirect URI
  `https://workdesk.thuongnm.info.vn/v1/auth/google/callback`;
- on the OAuth consent screen (Branding): application home page `https://workdesk.thuongnm.info.vn/`, privacy policy
  `https://workdesk.thuongnm.info.vn/privacy`, authorized domain `thuongnm.info.vn`. While the app's publishing status
  is *Testing*, only the listed test users can sign in; *In production* opens it to every Google account (the scopes
  are only `openid email profile`, which need no Google review).

Put the client's id and secret in `/opt/workdesk/.env` on the host, without printing them:

```
GOOGLE_CLIENT_ID=….apps.googleusercontent.com
GOOGLE_CLIENT_SECRET=…
```

then `systemctl restart workdesk-server`.
`curl -H 'Workdesk-Protocol: 3' https://workdesk.thuongnm.info.vn/v1/auth/providers` answers
`{"providers":["google"]}` when it is on, `{"providers":[]}` when it is off (the app then shows no sign-in button).
Without the header the request counts as protocol 1, which is no longer served (`426`).

### Invitation emails

The server emails invitations (DECISIONS D99) when `/opt/workdesk/.env` has SMTP settings. The public server sends
through a Gmail account with an app password (Google account → Security → App passwords; the account needs 2-Step
Verification). Add them on the host without printing them, then restart:

```
SMTP_HOST=smtp.gmail.com
SMTP_PORT=587
SMTP_TLS=starttls
SMTP_USERNAME=…@gmail.com
SMTP_PASSWORD=…            # the app password, spaces and all
SMTP_FROM=Workdesk <…@gmail.com>
```

Check them with one test email (it goes to the address given; systemd reads the file, so the values stay on the
host):

```bash
ssh <host> 'systemd-run --quiet --wait --pipe -p EnvironmentFile=/opt/workdesk/.env -p User=workdesk \
  /opt/workdesk/bin/workdesk-server --send-test-email you@example.com'
```

The log says `email=true` at start. The emails link to `/invite` on the website, so deploy the website too. Gmail
sends about 500 emails a day from one account; the server's own limits stay well below.

### Admin page

`https://workdesk.thuongnm.info.vn/admin` (DECISIONS D113, D114): the website's visits and download clicks, the
release downloads on GitHub and the accounts, read-only. It is `site/admin.html` (deployed with the website) calling
`/v1/admin/*` on the sync server; nginx needs no change (`/admin` is served as `admin.html`, `/v1/` is proxied). An
account is created, or given a new password (which signs it out everywhere), with:

```bash
scripts/create-admin.sh <host> <username>
```

It asks for the password here (twice, hidden) and pipes it over SSH to
`workdesk-server --set-admin-password <username>`, run like `--send-test-email` with the service's `.env` and user;
the password is never in a command line, a file or a log. Passwords are at least 8 characters. Change it later on the
page itself ("Đổi mật khẩu"). To remove an account:
`sudo -u postgres psql -d workdesk -c "DELETE FROM admin_users WHERE username = '<username>'"`.

The website's counts arrive at `POST /v1/stats/event` from `assets/count.js` on `/`, `/privacy` and `/invite`, and are
kept as daily totals in `site_daily_counts`. Release downloads come from GitHub's public API at most every 15 minutes
(`STATS_GITHUB_REPO` in `.env`, default `thuong-nm/workdesk`, `none` to turn it off).

## Updating

### The sync server

```bash
scripts/deploy-server.sh <host>
```

It cross-builds the release binary here for the host's CPU (`cargo zigbuild --release --locked -p workdesk-server
--target <uname -m>-unknown-linux-gnu.2.34`; setup in the script's header; the host needs glibc 2.34+), uploads it next to the running one, and then, on the host:

1. dumps the database to `/var/backups/workdesk/workdesk-predeploy-<YYYYmmdd-HHMMSS>.dump` (owned by `postgres`,
   mode `600`; removed by the nightly job after 14 days like every `workdesk-*.dump`). If the dump fails, the deploy
   stops and nothing is changed;
2. swaps the new binary in with a rename (the old one is kept as `workdesk-server.previous`), restarts the service
   and waits up to **90 s** for `GET http://127.0.0.1:8790/healthz` (at start the server retries the database for
   about a minute, then runs the migrations);
3. if the check fails: prints the last log lines, puts the previous binary back, restarts it and waits up to 90 s
   again. It then prints either `previous binary restored and healthy` or
   `ROLLBACK ALSO FAILED — restore the pre-deploy dump …, see DEPLOY.md → Updating` with the dump's path. It exits
   with status 1 in both cases (the update did not happen). On the very first deployment there is no previous
   binary: it reports the failure and leaves the service as it is.

A rollback across protocol 4 (Workdesk 1.3) puts back a server that does not know project roles: it reads every
developer as a manager (who sees the whole board) until the new release is deployed again.

Migrations only move forward, and they are **additive only**: new tables, new columns that are nullable or have a
default, new indexes; never a drop, rename or type change (see `crates/server/src/db.rs`). The server runs its
migrations with sqlx's `ignore_missing`, so the previous binary starts on a database that the new release already
migrated: it skips the migrations it does not know (it logs a warning naming them) and its queries still fit the
additive schema. That is what makes the automatic rollback a binary swap.

If the rollback also failed (for example a migration that broke the rule), restore the pre-deploy dump the script
named, with the previous binary in place (the script already put it back), as in
[Backups and restore](#backups-and-restore). Changes the server received between the dump and the restore are lost
from the server (see the note there).

Checks after an update:

```bash
curl -s https://workdesk.thuongnm.info.vn/healthz           # {"protocol":3,"status":"ok"} (the version deployed)
ssh <host> 'systemctl status workdesk-server --no-pager; journalctl -u workdesk-server -n 50 --no-pager'
```

### The website

```bash
scripts/deploy-site.sh <host>
```

The site is `site/` as it is in the working tree: plain HTML and CSS, a few lines of JavaScript, self-hosted fonts and
no build step (preview it with any static server; nginx maps `/privacy` to `privacy.html`). The script replaces the
`__V__` placeholders with the commit (`<hash>-dirty` when `site/` has uncommitted changes) so browsers fetch the new
CSS, JS and screenshots at once, uploads to `/var/www/workdesk-site/releases/<stamp>/`, switches `current` to it with a
rename, keeps the three newest releases, and checks `/`, `/privacy`, an asset, `/healthz`, a 404 and the published
version over HTTPS. nginx is not touched.

To go back to an earlier release: `cd /var/www/workdesk-site && ls releases`, then
`ln -sfn releases/<stamp> current.new && mv -Tf current.new current`.

`site/assets/doodles.svg` is generated by `node site/tools/doodles.mjs` (rough.js from `app/ui/node_modules`, fixed
seeds). The screenshots in `site/assets/img/` come from the UI's browser preview (`pnpm --dir app/ui dev`, mock
backend) at 1440 px wide and a device scale of 2, with an English demo board and notes (a temporary edit of
`app/ui/src/dev/mockBackend.ts`, never committed). `og.png` (1200 × 630) is an HTML page with the site's fonts, the
icon and the board screenshot, rendered by headless Chrome.

## Backups and restore

Dumps are in `/var/backups/workdesk/` (custom format). The nightly job keeps 14 days of them and removes every
`workdesk-*.dump` older than that (pre-deploy and manual dumps included; copy one elsewhere to keep it longer). Each
update takes a pre-deploy dump itself; take one by hand before other risky changes:

```bash
ssh <host> 'sudo -u postgres pg_dump -Fc workdesk > /var/backups/workdesk/workdesk-manual-$(date +%F-%H%M).dump'
```

Restore (replaces the database: it is dropped and created empty first, so nothing a newer release added (a table
the dump does not have) survives to break that release's migrations when it is deployed again):

```bash
systemctl stop workdesk-server
sudo -u postgres dropdb workdesk
sudo -u postgres createdb --owner=workdesk workdesk
sudo -u postgres psql -X -q -c "REVOKE CONNECT ON DATABASE workdesk FROM PUBLIC"
sudo -u postgres pg_restore --no-owner --role=workdesk -d workdesk /var/backups/workdesk/workdesk-<which>.dump
# Devices remember the last sequence number they pulled, which may be above the restored one: move the sequence far
# ahead so changes made after the restore are numbered above anything a device has seen.
sudo -u postgres psql -d workdesk -c "SELECT setval('records_server_seq', (SELECT last_value FROM records_server_seq) + 1000000000)"
systemctl start workdesk-server
curl -s http://127.0.0.1:8790/healthz
```

A restore is for disaster recovery: changes the server received after the dump are gone from the server. Devices
still hold them locally, but they do not send rows again that the server already accepted once, so such a row
reaches other devices only when it is edited again.

## Deleting an account (on request)

The [privacy policy](https://workdesk.thuongnm.info.vn/privacy) offers deletion on request (there is no self-service
delete yet). After confirming through a private channel that the request comes from the account's owner:

```bash
ssh <host> "sudo -u postgres psql -d workdesk -c \"SELECT id, email, name, created_at FROM users WHERE email = lower('someone@example.com')\""
ssh <host> "sudo -u postgres psql -d workdesk -c \"DELETE FROM users WHERE id = '<id from above>'\""
```

Deleting the user removes its Google identity, sessions, refresh tokens, sign-in state and every synced record
(`ON DELETE CASCADE`). Copies in backups age out within 14 days. The person's computers keep their local copy; if they
sign in again they get a new, empty account (and the app offers to copy their local data into it).

## Removing it

```bash
systemctl disable --now workdesk-server
rm /etc/nginx/sites-enabled/workdesk /etc/nginx/sites-available/workdesk && nginx -t && systemctl reload nginx
certbot delete --cert-name workdesk.thuongnm.info.vn
rm /etc/systemd/system/workdesk-server.service /etc/cron.d/workdesk-backup && systemctl daemon-reload
sudo -u postgres dropdb workdesk && sudo -u postgres dropuser workdesk
rm -r /opt/workdesk /var/www/workdesk-acme /var/www/workdesk-site   # and /var/backups/workdesk once the dumps are no longer needed
userdel workdesk
```

## Deployment record (2026-12-03)

What was done on the host, in order. Everything ran as root over SSH from the maintainer's machine.

1. **Read-only checks first.** `workdesk.thuongnm.info.vn` resolves to the address of the SSH host used; nothing
   listened on port 8790; `nginx -t` passed; no `workdesk` user, role, database, unit, site, folder or certificate
   existed; PostgreSQL 16 listens on localhost:5432 and accepts `scram-sha-256` passwords from 127.0.0.1; Rocketly's
   `/healthz` answered ok.
2. **`deploy/setup-host.sh`** (copied to `/root/workdesk-deploy/`): created the system user `workdesk`,
   `/opt/workdesk/{bin,.env}`, the role and database `workdesk` (`REVOKE CONNECT … FROM PUBLIC`), the unit (enabled),
   the bootstrap port-80 site, the certificate (`certbot certonly --webroot`, valid until 2027-03-03), the full site
   (`nginx -t`, `systemctl reload nginx`), `/var/backups/workdesk` and the backup job.
3. **Google sign-in:** `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` were piped from the maintainer's local,
   git-ignored `.env` into `/opt/workdesk/.env` over SSH (stdin; never printed, the file stays `root:root 600`).
4. **`scripts/deploy-server.sh`:** pre-deploy dump `workdesk-predeploy-20261203-012115.dump`, binary installed, service
   started, migrations ran, `/healthz` healthy (log: `google=true trust_proxy=true protocol=1`).
5. **Website:** `setup-host.sh` ran again with the new nginx site (the previous version of the site file is kept as
   `/etc/nginx/sites-available/workdesk.bak.20261203-014144`; `nginx -t`, reload), then `scripts/deploy-site.sh`.

Checks afterwards, all passed:

- `https://workdesk.thuongnm.info.vn/healthz` → `{"protocol":1,"status":"ok"}`; `/v1/auth/providers` →
  `{"providers":["google"]}`; an unknown `/v1/…` path → the server's JSON 404.
- `/v1/auth/google/start` with valid parameters redirects to `accounts.google.com` with the redirect URI
  `https://workdesk.thuongnm.info.vn/v1/auth/google/callback` and the scopes `openid email profile`, and Google shows its
  sign-in page (no `redirect_uri_mismatch` or `invalid_client`).
- Website: `/`, `/privacy`, assets and `robots.txt` → 200 with the right types, an unknown page → the 404 page;
  headers HSTS, CSP, `nosniff`, `Referrer-Policy`; gzip on CSS; port 80 redirects to HTTPS (checked on the host).
- `certbot renew --cert-name workdesk.thuongnm.info.vn --dry-run` succeeded; `renew_hook = systemctl reload nginx`;
  `certbot.timer` active.
- Rocketly's `/healthz` still `{"status":"ok"}`; the host's other sites answer as before.

Nothing outside the `workdesk` pieces was edited, restarted or removed: nginx was only tested and reloaded, never
restarted; no PostgreSQL, firewall or SSH configuration changed; no packages installed or upgraded.

Not verified on the host: a sign-in from the desktop app with a real Google account (needs a person) and a restore
drill from a dump. The nightly backup job's first run (03:20 host time) wrote `workdesk-2026-12-03.dump`.

## Deployment record: sync protocol 2 (2026-12-03, 04:05 UTC)

The server for Notes (commit `54343bc`), before any app that speaks protocol 2 was released. No database migration
and no nginx or PostgreSQL change came with it.

1. **Read-only checks.** The domain still resolves to the SSH host's address; `workdesk-server` active and
   `/healthz` → `{"protocol":1,"status":"ok"}`; the host's glibc is 2.39, like the build machine's; 76 GB free.
2. **`scripts/deploy-server.sh`:** pre-deploy dump `workdesk-predeploy-20261203-040538.dump`, binary swapped (the
   0.1.0 one kept as `workdesk-server.previous`), only `workdesk-server` restarted, healthy within the check (log:
   `protocol=2`, `database migrated` with nothing new to run, no warnings or errors).

Checks afterwards, all passed:

- `https://workdesk.thuongnm.info.vn/healthz` → `{"protocol":2,"status":"ok"}`; `/v1/auth/providers` →
  `{"providers":["google"]}`; an unknown `/v1/…` path → the server's JSON 404.
- `GET /v1/sync/pull` without a token → `401` with `Workdesk-Protocol: 1`, `2` or no header (version 1, Workdesk
  0.1.0, is still accepted), `426 unsupported_protocol` with `3`.
- A signed-in client's `GET /v1/sync/pull` was answered `200` a few seconds after the restart.
- Rocketly's `/healthz` still `{"status":"ok"}`; nginx active and untouched.

Rollback, if ever needed: put `workdesk-server.previous` back and restart; it runs on the same database (no
migration). Once an app that speaks protocol 2 is released, a rollback stops those apps from syncing (the 0.1.0
server answers them `426`) until protocol 2 is back; 0.1.0 apps would be sent notes again and drop them as an
unknown entity.

## Website update: Notes (2026-12-03, 05:03 UTC)

`scripts/deploy-site.sh` with commit `95feccb` (release `20261203-050341`): the Notes section, new board and Notes
screenshots, a new share image (its URL now carries the commit) and a privacy policy that covers notes. Only files
under `/var/www/workdesk-site/` changed; no nginx change, no reload. Checked over HTTPS afterwards: `/`, `/privacy`,
assets and the 404 page answer as before, every image and the CSS are byte-for-byte the repository's, no `__V__` is
left, the security headers are unchanged, and the page renders under the real CSP. Rocketly's `/healthz` still
`{"status":"ok"}`, and the host's other sites answer as before.

## Deployment record: sync protocol 3 (2026-12-03, 09:19 UTC)

The server for shared projects, per-field merge, task updates and custom fields (commit `386927a`, CI green with the
server API and end-to-end tests on PostgreSQL 16), before any app that speaks protocol 3 was released. One migration,
`20261203000001_projects`: two nullable columns on `records` (`field_hlcs`, `field_hlcs_stamp`) and the tables
`projects`, `project_members`, `project_invites` and `project_records`. No nginx, PostgreSQL, systemd or `.env` change.

1. **Read-only checks.** The domain still resolves to the SSH host's address; `workdesk-server` active and `/healthz`
   → `{"protocol":2,"status":"ok"}`; no warnings in its log for 24 hours; the host's glibc is 2.39, like the build
   machine's; 76 GB free; `nginx -t` passed; the host's other sites answered, and their status codes were noted to
   compare afterwards.
2. **`scripts/deploy-server.sh`:** pre-deploy dump `workdesk-predeploy-20261203-091953.dump`, binary swapped (the
   protocol-2 one kept as `workdesk-server.previous`), only `workdesk-server` restarted, healthy within the check (log:
   `protocol=3`, `database migrated`, no warnings or errors).

Checks afterwards, all passed:

- `https://workdesk.thuongnm.info.vn/healthz` → `{"protocol":3,"status":"ok"}`; `/v1/auth/providers` with
  `Workdesk-Protocol: 2` or `3` → `{"providers":["google"]}`.
- `GET /v1/sync/pull` without a token → `401` with `Workdesk-Protocol: 2` or `3`, `426 unsupported_protocol` with `1`,
  `4` or no header. Workdesk 0.1.0 is told to update (D73); 0.1.1 sends `2` on every request. Unlike before, any
  `/v1/` request without the header is now answered `426` (the curl checks above send it).
- `GET /v1/projects` without a token → `401`: the new route is reached through nginx.
- The browser routes of the sign-in stay unversioned: `/v1/auth/google/start` with valid parameters and no header
  redirects to `accounts.google.com` with the same redirect URI and the scopes `openid email profile`.
- The database lists the migration as applied; the two columns and the four tables exist, owned by `workdesk`.
- A signed-in client's `GET /v1/sync/pull` was answered `200` within a minute of the restart.
- Rocketly's `/healthz` still `{"status":"ok"}`; the host's other sites answer with the same status codes as before;
  nginx active and untouched.

Rollback, if ever needed: put `workdesk-server.previous` back and restart. The protocol-2 binary runs on the migrated
database (the migration is additive; it skips the migration it does not know and logs a warning; D78). Once an app
that speaks protocol 3 is released, a rollback stops those apps from syncing (`426`) and hides projects until
protocol 3 is back.

## Website update: privacy policy (2026-12-03, 09:21 UTC)

`scripts/deploy-site.sh` with commit `386927a` (release `20261203-092110`; the oldest release, `20261203-014713`, was
removed, three are kept). The site changed only in `privacy.html` since the last update (commit `bd73f12`): the policy
now covers shared projects, task dates, task updates, custom fields and per-field timestamps. Only files under
`/var/www/workdesk-site/` changed; no nginx change, no reload. Checked over HTTPS afterwards: `/`, `/privacy`, an
asset, `/healthz` and the 404 page answer as before, the live `/privacy` is byte-for-byte the repository's with the
version filled in (no `__V__` left), and the security headers are unchanged.

## Deployment record: sync protocol 4 and invitation emails (2026-12-04, 02:14 UTC)

The server for invitation emails and project roles (commit `8ee01b2`; its server code is the same as `84a5ec0`'s, CI
green with the server API and end-to-end tests on PostgreSQL 16), before any app that speaks protocol 4 was released.
One migration, `20261203000002_roles`: a `developer` column (default `false`) on `project_members` and
`project_invites`, and the index `project_records_task_children_idx`. One `.env` change; no nginx, PostgreSQL or
systemd change.

1. **Read-only checks.** The domain still resolves to the SSH host's address; `workdesk-server` active and `/healthz`
   → `{"protocol":3,"status":"ok"}`; `/opt/workdesk/.env` had no `SMTP_*` lines.
2. **`.env`:** backed up as `/opt/workdesk/.env.bak.20261204-021455`, then the six `SMTP_*` lines of the operator's
   local `.env` were appended over SSH without being printed (Invitation emails above). The file stays root, mode 600.
3. **`scripts/deploy-server.sh`:** pre-deploy dump `workdesk-predeploy-20261204-021624.dump`, binary swapped (the
   protocol-3 one kept as `workdesk-server.previous`), only `workdesk-server` restarted, healthy within the check (log:
   `email=true`, `database migrated`, `member people stored stored=1`, no warnings or errors). The binary still calls
   itself 1.2.0: it was built before the version bump.
4. **Test email:** `--send-test-email` (locale `vi`) through `systemd-run` with the service's `EnvironmentFile` and
   user, to the sending account itself: `smtp.gmail.com:587` accepted it, so systemd reads the app password with its
   spaces as the server expects.

Checks afterwards, all passed:

- `https://workdesk.thuongnm.info.vn/healthz` → `{"protocol":4,"status":"ok"}`; `/v1/auth/providers` with
  `Workdesk-Protocol: 2`, `3` or `4` → `{"providers":["google"]}`.
- `GET /v1/sync/pull` without a token → `401` with `Workdesk-Protocol: 2`, `3` or `4`; `426` with `1`, `5`, `+4` or
  no header. `GET /v1/projects` with `4` and no token → `401`.
- The database lists `20261203000002` as applied; both `developer` columns and the index exist.
- Signed-in 1.2 clients' `GET /v1/projects` and `/v1/sync/pull` were answered `200` within a minute of the restart.
- Rocketly's `/healthz` still `{"status":"ok"}`; the host's other sites answer (`200`, `307`, `302`); `nginx -t`
  passes and nginx was not touched.

Rollback, if ever needed: put `workdesk-server.previous` back and restart. The protocol-3 binary runs on the migrated
database (the migration is additive) and ignores the `SMTP_*` lines; it reads developers as managers (D100). Once an
app that speaks protocol 4 is released, a rollback stops those apps from syncing (`426`).

## Website update: invitation links (2026-12-04, 02:16 UTC)

`scripts/deploy-site.sh` with commit `8ee01b2` (release `20261204-021654`; the oldest release, `20261203-050216`, was
removed, three are kept). New: `/invite` (`invite.html`, `assets/invite.js`), the page the invitation emails link to;
the privacy policy's section on invitation emails and roles; the lighter app icon. Only files under
`/var/www/workdesk-site/` changed; no nginx change, no reload. Checked over HTTPS afterwards: `/`, `/privacy`,
`/invite`, an asset, `/healthz` and the 404 page answer as expected, and `/invite` keeps the site's CSP. In headless
Chrome (no app installed), `/invite#<uuid>` sets its button to `workdesk://project/<uuid>`, asks for that link, and
about 2.5 s later goes to `/#download`; `/invite#nope` says the link is incomplete and stays.

## Deployment record: the admin page (2026-12-04, 04:36 UTC)

The admin page and the website's anonymous counts (commit `3ba9d8c`, CI run 47266706841 green, the new admin API
tests included, on PostgreSQL 16). One migration, `20261204100000_admin`: the tables `admin_users`, `admin_sessions`
and `site_daily_counts`. No sync protocol change (still 4), no nginx, PostgreSQL, systemd or `.env` change.

1. **Read-only checks.** The domain still resolves to the SSH host's address; `workdesk-server` active, `/healthz` →
   `{"protocol":4,"status":"ok"}`, no warnings in its log for 6 hours; glibc 2.39 like the build machine; 76 GB free;
   `nginx -t` passed; the host's other sites' status codes were noted to compare afterwards.
2. **`scripts/deploy-server.sh`:** pre-deploy dump `workdesk-predeploy-20261204-043643.dump`, binary swapped (the
   previous one kept as `workdesk-server.previous`), only `workdesk-server` restarted, healthy within the check (log:
   `database migrated`, no warnings or errors). The database lists `20261204100000` as applied; the three tables are
   owned by `workdesk`.
3. **`scripts/deploy-site.sh`** (release `20261204-043703`; the oldest release, `20261203-050341`, was removed):
   `admin.html`, `assets/admin.{css,js}`, `assets/count.js` on `/`, `/privacy` and `/invite`, and the privacy policy's
   paragraph on the anonymous counts.
4. **`scripts/create-admin.sh`** created the account `thuongnm` (the password went through SSH's standard input).

Checks afterwards, all passed:

- `/admin` → 200 with the site's CSP and `noindex`; `GET /v1/admin/overview` without a cookie → `401`; a wrong
  password → `401 invalid_credentials`; the right one → `200` with `wd_admin=…; Path=/v1/admin; Max-Age=43200;
  HttpOnly; SameSite=Strict; Secure`; the overview (accounts, GitHub release downloads read without error) and the
  user list answered; after `logout` the cookie no longer works.
- In headless Chrome, under nginx's CSP: sign-in (wrong, then right), dashboard, the 7-day range, search, the
  password dialog's check and sign-out, with no console errors or CSP violations besides the expected `401`s.
- `POST /v1/stats/event` through nginx → `204`; with `DNT: 1` nothing was counted; one test view from a browser user
  agent was counted (`view:/` 1, `visitor` 1 on 4 December: the maintainer's own check, left in).
- `/healthz` → `{"protocol":4,"status":"ok"}`; `GET /v1/sync/pull` without a token → `401` with `Workdesk-Protocol`
  2, 3 or 4 and `426` with none or 5, as before; `/v1/auth/providers` → `{"providers":["google"]}`.
- Rocketly's `/healthz` → 200; the host's other sites answer with the same status codes as before; `nginx -t` passes
  and nginx was not touched.

Rollback, if ever needed: put `workdesk-server.previous` back and restart; it runs on the migrated database (the
migration only adds tables) and simply has no `/v1/admin/*` or `/v1/stats/event`: it answers them `426` (it versions
every `/v1/` path), so the admin page cannot sign in and the beacons are lost, which the pages ignore.

## Deployment record: sync protocol 5, drawings and notifications (2026-12-04, 06:56 UTC)

Workdesk 1.4.0's server (commit `f8abb22` on `feat/notifications`, CI run 47284275415 green: 503 Rust tests on
PostgreSQL with `WORKDESK_TEST_REQUIRE_DB=1`, the server API and e2e tests included). Protocol 5: the entities
`drawings` and `drawing_elements` and `GET /v1/notifications`; versions 2–4 are still served. One migration,
`20261204200000_notifications` (the table `notifications` and its indexes). Deployed before any app that speaks
protocol 5 was released. No nginx, PostgreSQL, systemd, `.env` or website change.

1. **Read-only checks.** The domain still resolves to the SSH host's address; `workdesk-server` active since the
   admin deploy, `/healthz` → `{"protocol":4,"status":"ok"}`, no warnings or errors in its log for 6 hours; glibc 2.39
   like the build machine; 76 GB free; `nginx -t` passed; the status codes of the host's six server names were noted.
2. **`scripts/deploy-server.sh`:** pre-deploy dump `workdesk-predeploy-20261204-065611.dump`, binary swapped (the
   previous one kept as `workdesk-server.previous`), only `workdesk-server` restarted, healthy at once with
   `{"protocol":5,"status":"ok"}` (log: `starting workdesk-server 1.4.0`, `database migrated`, no warnings or
   errors). The database lists `20261204200000` as applied; the table `notifications` is owned by `workdesk`.

Checks afterwards, all passed:

- `/healthz` → `{"protocol":5,"status":"ok"}`. `GET /v1/sync/pull` without a token → `401` with `Workdesk-Protocol`
  2, 3, 4 or 5 (each answer carrying `Workdesk-Protocol: 5`), and `426` with none, 1 or 6.
  `GET /v1/notifications?after=0` without a token → `401` with 3, 4 and 5. `/v1/auth/providers` →
  `{"providers":["google"]}`.
- Installed 1.3 copies kept syncing (`/v1/sync/pull` and `/v1/projects` → `200` in the log right after the restart).
- The admin API without a cookie → `401`; `POST /v1/stats/event` → `204`; `/`, `/admin` and `/invite` → `200`.
- Rocketly's `/healthz` → 200; the host's other sites answer with the same status codes as before; `nginx -t` passes
  and nginx was not touched.

Rollback, if ever needed: put `workdesk-server.previous` back and restart; it runs on the migrated database (the
migration only adds a table). Before 1.4.0 is released nothing notices. After it, 1.4 copies get `426` (the previous
server does not know protocol 5) and stop syncing until the protocol-5 server is back; 1.3 copies are not affected.

## Deployment record: task numbers, avatars and members-only project people (2026-12-04, 08:09 UTC)

The server of the task details work, for Workdesk 1.5 (commit `7f5619a` on `main`, CI run 47292463932 green: 537 Rust
tests on PostgreSQL with `WORKDESK_TEST_REQUIRE_DB=1`, the server API and e2e tests included). Protocol 5 unchanged
(new `data` keys and server behaviour only): task numbers, account pictures (`PUT` / `DELETE /v1/me/avatar`) and a
project's people kept to its members (DECISIONS D119–D123). One migration, `20261204300000_numbers_avatars` (the
tables `task_numbers` and `project_task_numbers`, the columns `users.google_avatar` and `users.custom_avatar`).
Deployed before any app that knows these keys was released. No nginx, PostgreSQL, systemd or `.env` change.

1. **Read-only checks.** The domain still resolves to the SSH host's address; `workdesk-server` active since the
   protocol-5 deploy, `/healthz` → `{"protocol":5,"status":"ok"}`, no warnings or errors in its log for 6 hours; glibc
   2.39; 76 GB free; `nginx -t` passed; the status codes of the host's six server names were noted. The database held
   4 accounts, 1 project, 55 personal and 49 project tasks, and 3 live people in that project that were no member's
   person, assigned 8 times: the user agreed to their removal before the deploy.
2. **`scripts/deploy-server.sh`** (from a clean worktree at `7f5619a`): pre-deploy dump
   `workdesk-predeploy-20261204-080903.dump`, binary swapped (the protocol-5 one of 1.4.0 kept as
   `workdesk-server.previous`), only `workdesk-server` restarted, healthy at once. Log: `starting workdesk-server
   1.4.0` (built before the version bump), `database migrated`, `people of projects who are not members deleted
   people=3 tasks=8`, `tasks numbered numbered=104`, no warnings or errors.

Checks afterwards, all passed:

- `/healthz` → `{"protocol":5,"status":"ok"}`. `GET /v1/sync/pull` without a token → `401` with `Workdesk-Protocol`
  2, 3, 4 or 5 (each answer carrying `Workdesk-Protocol: 5`), and `426` with none, 1 or 6. `PUT` and
  `DELETE /v1/me/avatar` and `GET /v1/notifications` without a token → `401`. `/v1/auth/providers` →
  `{"providers":["google"]}`.
- The database lists `20261204300000` as applied; both tables are owned by `workdesk` and hold 55 and 49 numbers;
  no live non-member person is left in a project.
- Installed copies kept syncing (`/v1/projects` and `/v1/sync/pull` → `200` in the log within 4 s of the restart).
- The admin API without a cookie → `401`; `/`, `/admin`, `/invite` and `/privacy` → `200`.
- Rocketly's `/healthz` → 200; the host's other sites answer with the same status codes as before; `nginx -t` passes
  and nginx was not touched.

Rollback, if ever needed: put `workdesk-server.previous` back and restart; it runs on the migrated database (the
migration only adds tables and columns) and stores pushed task numbers as they come, which the next newer binary
checks again at its start. The removed people stay removed: only the pre-deploy dump brings them back (losing what
the server received since).

## Website update: privacy policy for pictures and task codes (2026-12-04, 08:10 UTC)

`scripts/deploy-site.sh` from the same worktree: release `20261204-081012` (website `7f5619a`; the previous one was
built from `3ba9d8c`), the oldest kept release `20261203-092110` removed. Only `site/privacy.html` changed: the Google
profile picture and an uploaded picture, task numbers, a task's source detail and who created or moved a task. The
script's checks passed (`/`, `/privacy`, `/invite`, `/admin`, an asset and `/healthz` → `200`, a missing page →
`404`), and `/privacy` serves the new text with `?v=7f5619a`. nginx was not touched.

## Website update: the Microsoft Store link (2026-12-07, 10:15 UTC)

`scripts/deploy-site.sh` from `~/projects/workdesk` on `main`: release `20261207-101543` (website `715f29d`; the
previous one, `20261204-081012`, was built from `7f5619a`), the oldest kept release `20261204-021654` removed. Before
it, read-only: the domain's DNS answer is the host the `thuongnm` alias reaches. Only `site/index.html` changed: the
Windows download card has a "Get it from Microsoft Store" button
(`https://apps.microsoft.com/detail/9NSDCH7394V6`, which answers `200` with the Work Desk page), and the fine print
says the Store copy installs without the SmartScreen question, is updated by the Store and keeps its own data. The
script's checks passed (`/`, `/privacy`, `/invite`, `/admin`, an asset and `/healthz` → `200`, a missing page →
`404`), and `/` serves the button with `?v=715f29d`. nginx was not touched. Rollback: point `current` back at
`releases/20261204-081012`.
