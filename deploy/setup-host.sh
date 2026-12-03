#!/usr/bin/env bash
# One-time setup of the Workdesk sync server on a host that already runs nginx, certbot and PostgreSQL for other
# sites (DEPLOY.md). Run as root ON THE HOST from a copy of this deploy/ folder:
#
#   scp -r deploy <host>:/root/workdesk-deploy && ssh <host> 'bash /root/workdesk-deploy/setup-host.sh'
#
# It refuses to start when port 8790 is already listened on by anything but workdesk-server. It only creates things
# named "workdesk" and never edits, restarts or removes anything else:
#   - system user `workdesk`, /opt/workdesk/{bin,.env}
#   - PostgreSQL role + database `workdesk` (random password generated here, never printed)
#   - systemd unit workdesk-server (enabled; the first scripts/deploy-server.sh run starts it)
#   - nginx site /etc/nginx/sites-available/workdesk (+ symlink), certificate via certbot --webroot, `nginx -t` then
#     `systemctl reload nginx` (never restart); if `nginx -t` fails, our change is taken out again
#   - /var/www/workdesk-site for the website (scripts/deploy-site.sh publishes site/ there)
#   - nightly pg_dump of the workdesk database (/etc/cron.d/workdesk-backup, /var/backups/workdesk, 14 days)
# Safe to run again: existing pieces are kept (an existing file that differs is backed up with a timestamp suffix
# before it is replaced).
set -euo pipefail

DOMAIN=workdesk.thuongnm.info.vn
PORT=8790
HERE=$(cd "$(dirname "$0")" && pwd)
STAMP=$(date +%Y%m%d-%H%M%S)
SITE=/etc/nginx/sites-available/workdesk
SITE_LINK=/etc/nginx/sites-enabled/workdesk
ENV_FILE=/opt/workdesk/.env

[ "$(id -u)" = 0 ] || { echo "run as root" >&2; exit 1; }
for f in systemd/workdesk-server.service nginx/workdesk-http.conf nginx/workdesk.conf cron/workdesk-backup; do
  [ -f "$HERE/$f" ] || { echo "missing $HERE/$f" >&2; exit 1; }
done

# The server listens on 127.0.0.1:$PORT and nginx proxies to it: refuse to go on (before changing anything) when
# another program already listens on that port, on any address.
command -v ss >/dev/null || { echo "ss (iproute2) is needed to check port $PORT" >&2; exit 1; }
listeners=$(ss -Hltnp "sport = :$PORT")
if [ -n "$listeners" ]; then
  others=$(grep -v 'users:(("workdesk-server",' <<<"$listeners" || true)
  if [ -n "$others" ]; then
    echo "port $PORT is already in use by another program:" >&2
    echo "$others" >&2
    echo "workdesk-server needs it (nginx proxies to 127.0.0.1:$PORT). Free the port, or change it in this script," \
      "deploy/nginx/workdesk.conf and scripts/deploy-server.sh. Nothing was changed." >&2
    exit 1
  fi
fi

say() { printf '\n== %s\n' "$*"; }

# Installs $1 at $2 (mode $3); an existing different file is kept as $2.bak.<stamp>.
place() {
  local src=$1 dst=$2 mode=$3
  if [ -e "$dst" ]; then
    if cmp -s "$src" "$dst"; then echo "unchanged: $dst"; return 0; fi
    cp -a "$dst" "$dst.bak.$STAMP"
    echo "backed up: $dst -> $dst.bak.$STAMP"
  fi
  install -m "$mode" -o root -g root "$src" "$dst"
  echo "installed: $dst"
}

reload_nginx_or_undo() {
  # $@: commands that undo our nginx change if the configuration test fails
  if nginx -t; then
    systemctl reload nginx
    echo "nginx reloaded"
  else
    echo "nginx -t failed; taking the Workdesk change out again" >&2
    "$@"
    nginx -t && systemctl reload nginx
    exit 1
  fi
}

say "system user and folders"
if id workdesk >/dev/null 2>&1; then
  echo "user workdesk exists"
else
  useradd --system --home-dir /nonexistent --no-create-home --shell /usr/sbin/nologin workdesk
  echo "created user workdesk"
fi
install -d -m 755 -o root -g root /opt/workdesk /opt/workdesk/bin

say "PostgreSQL role and database"
role_exists=$(sudo -u postgres psql -XAtc "SELECT 1 FROM pg_roles WHERE rolname = 'workdesk'")
db_exists=$(sudo -u postgres psql -XAtc "SELECT 1 FROM pg_database WHERE datname = 'workdesk'")
if [ -z "$role_exists" ]; then
  [ ! -e "$ENV_FILE" ] || { echo "$ENV_FILE exists but the role does not; fix by hand" >&2; exit 1; }
  umask 077
  PW=$(openssl rand -hex 24)
  JWT=$(openssl rand -base64 48 | tr -d '\n')
  # Through stdin, so the password is neither printed nor visible in the process list. The SETs (this session
  # only; superuser) keep the statement out of PostgreSQL's log even where the host logs statements, slow ones, or
  # the statement of an error.
  sudo -u postgres psql -X -q -v ON_ERROR_STOP=1 <<SQL
SET log_statement = 'none';
SET log_min_duration_statement = -1;
SET log_min_error_statement = 'panic';
CREATE ROLE workdesk LOGIN PASSWORD '$PW';
SQL
  cat > "$ENV_FILE" <<ENV
# Workdesk sync server (systemd EnvironmentFile; root:root 0600). Generated on this host by deploy/setup-host.sh.
DATABASE_URL=postgres://workdesk:$PW@127.0.0.1:5432/workdesk
JWT_SECRET=$JWT
BIND_ADDR=127.0.0.1:$PORT
PUBLIC_URL=https://$DOMAIN
TRUST_PROXY=true
RUST_LOG=info
# Sign in with Google: a Google OAuth client of type "Web application" with the authorized redirect URI
#   https://$DOMAIN/v1/auth/google/callback
# Fill in both lines, uncomment them, then: systemctl restart workdesk-server
# GOOGLE_CLIENT_ID=
# GOOGLE_CLIENT_SECRET=
ENV
  unset PW JWT
  chown root:root "$ENV_FILE"
  chmod 600 "$ENV_FILE"
  echo "created role workdesk and $ENV_FILE (secrets not shown)"
else
  [ -e "$ENV_FILE" ] || { echo "role workdesk exists but $ENV_FILE does not; fix by hand" >&2; exit 1; }
  echo "role workdesk exists; keeping $ENV_FILE"
fi
if [ -z "$db_exists" ]; then
  sudo -u postgres psql -X -q -v ON_ERROR_STOP=1 -c "CREATE DATABASE workdesk OWNER workdesk"
  echo "created database workdesk"
else
  echo "database workdesk exists"
fi
# Only the owner (and superusers) may connect to it.
sudo -u postgres psql -X -q -v ON_ERROR_STOP=1 -c "REVOKE CONNECT ON DATABASE workdesk FROM PUBLIC"

say "systemd unit"
place "$HERE/systemd/workdesk-server.service" /etc/systemd/system/workdesk-server.service 644
systemctl daemon-reload
systemctl enable workdesk-server
echo "enabled workdesk-server (scripts/deploy-server.sh uploads the binary and starts it)"

say "nginx site and certificate"
install -d -m 755 -o root -g root /var/www/workdesk-acme /var/www/workdesk-site /var/www/workdesk-site/releases
if [ ! -e "/etc/letsencrypt/live/$DOMAIN/fullchain.pem" ]; then
  if [ ! -e "$SITE" ]; then
    place "$HERE/nginx/workdesk-http.conf" "$SITE" 644
    ln -sfn "$SITE" "$SITE_LINK"
    reload_nginx_or_undo rm -f "$SITE_LINK" "$SITE"
  fi
  # certonly + webroot: certbot never edits nginx files. The deploy hook is stored in this certificate's renewal
  # file only (not a global hook).
  certbot certonly --webroot -w /var/www/workdesk-acme -d "$DOMAIN" \
    --non-interactive --agree-tos --keep-until-expiring \
    --deploy-hook "systemctl reload nginx"
fi
if [ -e "$SITE" ] && cmp -s "$HERE/nginx/workdesk-http.conf" "$SITE"; then
  # Our own bootstrap site from just above: replaced without keeping a copy; an undo puts it back.
  install -m 644 -o root -g root "$HERE/nginx/workdesk.conf" "$SITE"
  echo "installed: $SITE"
  ln -sfn "$SITE" "$SITE_LINK"
  reload_nginx_or_undo install -m 644 -o root -g root "$HERE/nginx/workdesk-http.conf" "$SITE"
else
  had_site=0; [ -e "$SITE" ] && had_site=1
  place "$HERE/nginx/workdesk.conf" "$SITE" 644
  ln -sfn "$SITE" "$SITE_LINK"
  if [ "$had_site" = 1 ] && [ -e "$SITE.bak.$STAMP" ]; then
    reload_nginx_or_undo mv -f "$SITE.bak.$STAMP" "$SITE"
  elif [ "$had_site" = 0 ]; then
    reload_nginx_or_undo rm -f "$SITE_LINK" "$SITE"
  else
    echo "nginx site unchanged"
  fi
fi

say "nightly backup"
install -d -m 700 -o postgres -g postgres /var/backups/workdesk
place "$HERE/cron/workdesk-backup" /etc/cron.d/workdesk-backup 644

say "done"
echo "Next, from the repository: scripts/deploy-server.sh <ssh-host> (builds, uploads and starts the server) and"
echo "scripts/deploy-site.sh <ssh-host> (publishes the website)."
