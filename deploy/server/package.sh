#!/usr/bin/env bash
# Put the server, the console and the licence into one archive.
#
#   deploy/server/package.sh TARGET BINARY CONSOLE_DIST OUT_DIR
set -euo pipefail

target=$1 binary=$2 console=$3 out=$4
root=$(cd "$(dirname "$0")/../.." && pwd)
name=gitgit-server
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

[ -f "$console/index.html" ] || { echo "no console in $console" >&2; exit 1; }
mkdir -p "$stage/$name/bin" "$out"
cp "$binary" "$stage/$name/bin/"
cp -R "$console" "$stage/$name/console"
cp "$root/LICENSE" "$stage/$name/LICENSE"
cp "$root/deploy/server/CORRESPONDING-SOURCE.md" "$stage/$name/"

out=$(cd "$out" && pwd)
cd "$stage"
case $target in
    *windows*) 7z a -bso0 -tzip "$out/$name-$target.zip" "$name" ;;
    *)
        chmod 755 "$name/bin/gitgit"
        tar --owner=0 --group=0 --numeric-owner -czf "$out/$name-$target.tar.gz" "$name" 2>/dev/null ||
            tar -czf "$out/$name-$target.tar.gz" "$name" # macOS has another tar
        ;;
esac
