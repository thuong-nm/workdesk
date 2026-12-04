#!/usr/bin/env bash
# Publishes the website (site/) to a host set up with deploy/setup-host.sh (DEPLOY.md → Website).
#
#   scripts/deploy-site.sh <ssh-host>        e.g. scripts/deploy-site.sh thuongnm
#
# The pages ask for their CSS, JS and screenshots with ?v=<commit> so browsers fetch the new ones at once. Each deploy
# is uploaded to /var/www/workdesk-site/releases/<stamp>/ and the `current` symlink (nginx's root) is switched to it
# with a rename, so visitors never see half a site; the three newest releases are kept. No nginx change, no reload.
set -euo pipefail
host=${1:?usage: $0 <ssh-host>}
root=$(cd "$(dirname "$0")/.." && pwd)
domain=workdesk.thuongnm.info.vn

version=$(git -C "$root" rev-parse --short HEAD)
if [ -n "$(git -C "$root" status --porcelain -- site)" ]; then version="$version-dirty"; fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
rsync -a --exclude tools/ "$root/site/" "$stage/"
find "$stage" -name '*.html' -exec sed -i "s/__V__/$version/g" {} +
if grep -rl '__V__' "$stage" >/dev/null; then echo "a __V__ placeholder is left in $stage" >&2; exit 1; fi
for f in index.html privacy.html 404.html invite.html admin.html favicon.ico assets/site.css assets/site.js \
  assets/invite.js assets/count.js assets/admin.css assets/admin.js assets/doodles.svg; do
  [ -f "$stage/$f" ] || { echo "site/$f is missing" >&2; exit 1; }
done

stamp=$(date +%Y%m%d-%H%M%S)
release=/var/www/workdesk-site/releases/$stamp
echo "uploading the website ($version, $(du -sh "$stage" | cut -f1)) to $host:$release"
ssh "$host" "test -d /var/www/workdesk-site/releases" ||
  { echo "/var/www/workdesk-site/releases is missing on $host: run deploy/setup-host.sh first" >&2; exit 1; }
rsync -rlt --no-owner --no-group --chmod=D755,F644 "$stage/" "$host:$release/"

ssh "$host" STAMP="$stamp" 'bash -s' <<'REMOTE'
set -euo pipefail
cd /var/www/workdesk-site
ln -sfn "releases/$STAMP" current.new
mv -Tf current.new current
echo "current -> releases/$STAMP"
# Keep the three newest releases (names are timestamps, so they sort by age); never the one just published.
for old in $(ls -1 releases | sort | head -n -3); do
  if [ "$old" != "$STAMP" ]; then
    rm -rf -- "releases/$old"
    echo "removed old release $old"
  fi
done
REMOTE

check() {
  local path=$1 want=$2 got
  got=$(curl -s -o /dev/null -w '%{http_code}' --max-time 15 "https://$domain$path")
  if [ "$got" != "$want" ]; then echo "check failed: $path answered $got (expected $want)" >&2; return 1; fi
  echo "ok: $path $got"
}
check / 200
check /privacy 200
check /invite 200
check /admin 200
check /assets/site.css 200
check /healthz 200
check /no-such-page 404
home=$(curl -s --max-time 15 "https://$domain/")
if ! grep -qF "site.css?v=$version" <<<"$home"; then
  echo "check failed: the home page is not the version just published ($version)" >&2
  exit 1
fi
echo "website $version is live at https://$domain/"
