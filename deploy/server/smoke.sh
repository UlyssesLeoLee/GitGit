#!/usr/bin/env bash
# Use an installed server the way its users do.
#
#   GITGIT="sudo gitgit" URL=http://127.0.0.1:8080 REPO=demo deploy/server/smoke.sh
set -euo pipefail

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() { echo "::error::$*"; exit 1; }
# The command may be several words.
gitgit() { $GITGIT "$@"; }

curl -fsS "$URL/api/health" | grep -q '"status":"ok"' || fail 'no health'
curl -fsS "$URL/" | grep -q '<div id="root"' || fail 'no console'
curl -fsS "$URL/repos/$REPO/files" | grep -q '<div id="root"' || fail 'no console after a reload'
script=$(curl -fsS "$URL/" | grep -o '/assets/[^"]*\.js' | head -1)
curl -fsS -o /dev/null -w '%{content_type}' "$URL$script" | grep -q javascript || fail 'no script'
[ "$(curl -s -o /dev/null -w '%{http_code}' "$URL/api/repos")" = 401 ] || fail 'the API is open'

# With the settings of the server, so it is the server's repository.
gitgit init-repo "$REPO"
gitgit user add "$REPO-dev"
gitgit access grant "$REPO" "$REPO-dev" maintainer
token=$(gitgit token create "$REPO-dev" smoke --scopes write_repository | tr -d '\r' | tail -1)
[ -n "$token" ] || fail 'no token'
remote=${URL/:\/\//://$REPO-dev:$token@}/repos/$REPO.git

git init -q -b main "$work/a"
cd "$work/a"
git config user.name smoke
git config user.email smoke@localhost
echo hello >file.txt
git add .
git commit -qm first
git push -q "$remote" main
git clone -q "$remote" "$work/b"
[ "$(cat "$work/b/file.txt")" = hello ] || fail 'the clone is not what was pushed'
echo "    ok  $REPO"
