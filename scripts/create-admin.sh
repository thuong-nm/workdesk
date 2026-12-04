#!/usr/bin/env bash
# Creates an account of the admin page (https://<domain>/admin), or sets a new password for an existing one (which
# signs it out everywhere), on a host set up with deploy/setup-host.sh (DEPLOY.md → Admin page).
#
#   scripts/create-admin.sh <ssh-host> <username>        e.g. scripts/create-admin.sh thuongnm thuongnm
#
# The password is asked for here (twice, not shown; or read from standard input when it is not a terminal) and
# reaches `workdesk-server --set-admin-password` on the host through SSH's standard input: it never appears in a
# command line, a file or a log. The command runs with the service's own environment file and user, like
# `--send-test-email`, so the database password stays on the host.
set -euo pipefail
host=${1:?usage: $0 <ssh-host> <username>}
username=${2:?usage: $0 <ssh-host> <username>}

if ! [[ $username =~ ^[A-Za-z0-9._-]{3,64}$ ]]; then
  echo "a username is 3 to 64 characters: letters, digits, '.', '_' or '-'" >&2
  exit 1
fi

if [ -t 0 ]; then
  read -rsp "New password for admin $username: " password; echo
  read -rsp "Again: " again; echo
  if [ "$password" != "$again" ]; then echo "the two passwords differ" >&2; exit 1; fi
else
  IFS= read -r password || true
fi
if [ "${#password}" -lt 8 ]; then echo "the password must be at least 8 characters" >&2; exit 1; fi

printf '%s\n' "$password" | ssh "$host" \
  "systemd-run --quiet --wait --pipe -p EnvironmentFile=/opt/workdesk/.env -p User=workdesk \
   /opt/workdesk/bin/workdesk-server --set-admin-password '$username'"
