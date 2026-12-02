#!/usr/bin/env bash
# Builds the Workdesk sync server and updates it on a host set up with deploy/setup-host.sh (DEPLOY.md).
#
#   scripts/deploy-server.sh <ssh-host>        e.g. scripts/deploy-server.sh thuongnm
#
# The binary is uploaded next to the running one and swapped atomically (rename), the service is restarted and
# /healthz checked; when the check fails the previous binary is put back and restarted. Database migrations run when
# the server starts (they are forward-only: see DEPLOY.md → Updating).
#
# The binary is built on this machine: the host needs a glibc at least as new as the build machine's
# (Ubuntu 24.04 → 2.39).
set -euo pipefail
host=${1:?usage: $0 <ssh-host>}
root=$(cd "$(dirname "$0")/.." && pwd)
port=8790

cargo build --release --locked -p workdesk-server --manifest-path "$root/Cargo.toml"
bin="$root/target/release/workdesk-server"
[ -x "$bin" ] || { echo "build output missing: $bin" >&2; exit 1; }
echo "uploading $(du -h "$bin" | cut -f1) binary to $host"
scp -q "$bin" "$host:/opt/workdesk/bin/workdesk-server.new"

ssh "$host" PORT="$port" 'bash -s' <<'REMOTE'
set -euo pipefail
cd /opt/workdesk/bin
chmod 755 workdesk-server.new
if [ -f workdesk-server ]; then cp -p workdesk-server workdesk-server.previous; fi
mv -f workdesk-server.new workdesk-server
systemctl restart workdesk-server
for _ in $(seq 1 20); do
  if body=$(curl -sf "http://127.0.0.1:$PORT/healthz"); then
    echo "healthy: $body"
    exit 0
  fi
  sleep 1
done
echo "health check failed; restoring the previous binary" >&2
journalctl -u workdesk-server -n 30 --no-pager >&2 || true
if [ -f workdesk-server.previous ]; then
  mv -f workdesk-server.previous workdesk-server
  systemctl restart workdesk-server
  echo "previous binary restored" >&2
fi
exit 1
REMOTE
