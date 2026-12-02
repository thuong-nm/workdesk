# Deploying the sync server

How the public Workdesk sync server (`https://workdesk.thuongnm.info.vn`) runs, and how to update and restore it.
The host is a Linux VPS (Ubuntu 24.04) that also serves other sites with nginx, certbot and PostgreSQL 16; the
Workdesk pieces are all named `workdesk` and nothing else on the host is changed. Secrets live only on the host.

> **Status:** not deployed yet. This file describes the procedure; it is updated with what was actually done once
> the server is live.

## Layout on the host

| What | Where |
|---|---|
| Binary | `/opt/workdesk/bin/workdesk-server` (previous one kept as `workdesk-server.previous` during an update) |
| Configuration and secrets | `/opt/workdesk/.env` — `root:root`, mode `600`, read by systemd only |
| Service | systemd unit `workdesk-server` (`/etc/systemd/system/workdesk-server.service`), user `workdesk`, sandboxed |
| Listens on | `127.0.0.1:8790` (loopback only) |
| Database | PostgreSQL database `workdesk`, owned by role `workdesk` (random password, in `.env`); `CONNECT` revoked from `PUBLIC`; Postgres stays on localhost |
| Reverse proxy | nginx site `/etc/nginx/sites-available/workdesk` (+ symlink in `sites-enabled`): only `workdesk.thuongnm.info.vn`; proxies `/v1/` and `/healthz`; everything else is 404 |
| Access log | `/var/log/nginx/workdesk.access.log`, paths only (the sign-in URLs carry one-time codes in their query) |
| Certificate | Let's Encrypt via `certbot certonly --webroot -w /var/www/workdesk-acme`, renewed by certbot's timer, deploy hook `systemctl reload nginx` |
| Backups | `/etc/cron.d/workdesk-backup`: `pg_dump -Fc workdesk` at 03:20 to `/var/backups/workdesk/workdesk-YYYY-MM-DD.dump`, kept 14 days; plus `workdesk-predeploy-<stamp>.dump` taken by every update. Folder `postgres:postgres` `700`, dumps mode `600` |

The files themselves are in [`deploy/`](deploy/): `systemd/workdesk-server.service`, `nginx/workdesk-http.conf`
(bootstrap, before the certificate exists), `nginx/workdesk.conf`, `cron/workdesk-backup` and `setup-host.sh`.

## First setup

Prerequisites: DNS `workdesk.thuongnm.info.vn` points at the host; nginx, certbot and PostgreSQL are installed.

```bash
scp -r deploy <host>:/root/workdesk-deploy
ssh <host> 'bash /root/workdesk-deploy/setup-host.sh'
scripts/deploy-server.sh <host>
```

`setup-host.sh` (idempotent, run as root on the host) first refuses to go on, changing nothing, when another program
already listens on port 8790 (checked with `ss -ltnp`). It then creates the system user, `/opt/workdesk`, the role and
database with a random password (the `CREATE ROLE` runs with statement logging switched off for its session, so the
password never reaches PostgreSQL's log), `/opt/workdesk/.env` with a random `JWT_SECRET` (generated on the host,
never printed), the systemd unit, the nginx site and certificate (`nginx -t` then `systemctl reload nginx`; if the
test fails it takes its own files out again) and the backup job. An existing file it would replace is first copied
next to itself as `<file>.bak.<timestamp>`. Migrations run when the server starts.

### Google sign-in

In the Google Cloud Console, an OAuth client of type **Web application** with the authorized redirect URI
`https://workdesk.thuongnm.info.vn/v1/auth/google/callback`. Put its id and secret in `/opt/workdesk/.env`:

```
GOOGLE_CLIENT_ID=….apps.googleusercontent.com
GOOGLE_CLIENT_SECRET=…
```

then `systemctl restart workdesk-server`. `curl https://workdesk.thuongnm.info.vn/v1/auth/providers` answers
`{"providers":["google"]}` when it is on, `{"providers":[]}` when it is off (the app then shows no sign-in button).

## Updating

```bash
scripts/deploy-server.sh <host>
```

It builds the release binary here (`cargo build --release --locked -p workdesk-server`; the host's glibc must be at
least the build machine's), uploads it next to the running one, and then, on the host:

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
curl -s https://workdesk.thuongnm.info.vn/healthz           # {"status":"ok","protocol":1}
ssh <host> 'systemctl status workdesk-server --no-pager; journalctl -u workdesk-server -n 50 --no-pager'
```

## Backups and restore

Dumps are in `/var/backups/workdesk/` (custom format). The nightly job keeps 14 days of them and removes every
`workdesk-*.dump` older than that (pre-deploy and manual dumps included; copy one elsewhere to keep it longer). Each
update takes a pre-deploy dump itself; take one by hand before other risky changes:

```bash
ssh <host> 'sudo -u postgres pg_dump -Fc workdesk > /var/backups/workdesk/workdesk-manual-$(date +%F-%H%M).dump'
```

Restore (replaces the database: it is dropped and created empty first, so nothing a newer release added — a table
the dump does not have — survives to break that release's migrations when it is deployed again):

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

## Removing it

```bash
systemctl disable --now workdesk-server
rm /etc/nginx/sites-enabled/workdesk /etc/nginx/sites-available/workdesk && nginx -t && systemctl reload nginx
certbot delete --cert-name workdesk.thuongnm.info.vn
rm /etc/systemd/system/workdesk-server.service /etc/cron.d/workdesk-backup && systemctl daemon-reload
sudo -u postgres dropdb workdesk && sudo -u postgres dropuser workdesk
rm -r /opt/workdesk /var/www/workdesk-acme      # and /var/backups/workdesk once the dumps are no longer needed
userdel workdesk
```
