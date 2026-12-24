#!/usr/bin/env bash
# Builds the Workdesk sync server and updates it on a host set up with deploy/setup-host.sh (DEPLOY.md).
#
#   scripts/deploy-server.sh <ssh-host>        e.g. scripts/deploy-server.sh thuongnm
#
# On the host: a pre-deploy dump of the database (/var/backups/workdesk/workdesk-predeploy-<stamp>.dump; the deploy
# stops if it fails), then the binary uploaded next to the running one is swapped in atomically (rename), the service
# restarted and /healthz awaited for up to 90 s (the server retries the database for about a minute at start).
# When the check fails, the previous binary is put back, restarted and checked the same way; the script then says
# whether the rollback is healthy or also failed (then restore the pre-deploy dump: DEPLOY.md → Updating) and exits 1.
# Database migrations run when the server starts; they are additive only, so the previous binary runs on a migrated
# database (DEPLOY.md → Updating).
#
# The binary is cross-built here with cargo-zigbuild for the host's CPU (its `uname -m`: x86_64 or aarch64) against
# glibc 2.34, so it runs on Ubuntu 22.04+ / Debian 12+. One-time setup on this machine: zig on PATH (ziglang.org),
# `cargo install --locked cargo-zigbuild`, `rustup target add aarch64-unknown-linux-gnu`.
set -euo pipefail
host=${1:?usage: $0 <ssh-host>}
root=$(cd "$(dirname "$0")/.." && pwd)
port=8790

target="$(ssh "$host" uname -m)-unknown-linux-gnu"
cargo zigbuild --release --locked -p workdesk-server --target "$target.2.34" --manifest-path "$root/Cargo.toml"
bin="$root/target/$target/release/workdesk-server"
[ -x "$bin" ] || { echo "build output missing: $bin" >&2; exit 1; }
echo "uploading $(du -h "$bin" | cut -f1) binary to $host"
scp -q "$bin" "$host:/opt/workdesk/bin/workdesk-server.new"

ssh "$host" PORT="$port" 'bash -s' <<'REMOTE'
set -euo pipefail
cd /opt/workdesk/bin
chmod 755 workdesk-server.new

# Waits up to 90 s for a healthy /healthz (the server retries the database for about 60 s before giving up).
wait_healthy() {
  local deadline=$((SECONDS + 90)) body
  while [ "$SECONDS" -lt "$deadline" ]; do
    if body=$(curl -sf --max-time 5 "http://127.0.0.1:$PORT/healthz"); then
      echo "healthy: $body"
      return 0
    fi
    sleep 1
  done
  return 1
}

# The database as it is before this release's migrations run. Named like the nightly dumps (workdesk-*.dump), so the
# nightly job removes it after 14 days; postgres-owned, mode 600, in the postgres-only folder.
backups=/var/backups/workdesk
dump="$backups/workdesk-predeploy-$(date +%Y%m%d-%H%M%S).dump"
install -d -m 700 -o postgres -g postgres "$backups"
if ! sudo -u postgres sh -c 'umask 077 && pg_dump -Fc workdesk > "$1.tmp" && mv -f "$1.tmp" "$1"' sh "$dump"; then
  sudo -u postgres rm -f "$dump.tmp"
  rm -f workdesk-server.new
  echo "pre-deploy dump failed; nothing was changed" >&2
  exit 1
fi
echo "pre-deploy dump: $dump"

if [ -f workdesk-server ]; then cp -p workdesk-server workdesk-server.previous; fi
mv -f workdesk-server.new workdesk-server
systemctl restart workdesk-server || true
if wait_healthy; then
  exit 0
fi

echo "health check failed after 90 s; last log lines:" >&2
journalctl -u workdesk-server -n 40 --no-pager >&2 || true
if [ ! -f workdesk-server.previous ]; then
  echo "no previous binary to put back (first deployment); the service is left as it is" >&2
  exit 1
fi
echo "restoring the previous binary" >&2
mv -f workdesk-server.previous workdesk-server
systemctl restart workdesk-server || true
if wait_healthy >&2; then
  echo "previous binary restored and healthy" >&2
else
  journalctl -u workdesk-server -n 40 --no-pager >&2 || true
  echo "ROLLBACK ALSO FAILED — restore the pre-deploy dump $dump, see DEPLOY.md → Updating" >&2
fi
exit 1
REMOTE
