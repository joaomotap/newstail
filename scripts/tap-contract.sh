#!/usr/bin/env bash
# Run against the complete release directory, without GitHub credentials.
set -euo pipefail
version=${1:?expected VERSION DIST}
dist=${2:?expected VERSION DIST}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
script=$(dirname "$0")/update-tap.sh
"$script" example "$version" "$dist" --dry-run > "$tmp/newstail.rb"
ruby -c "$tmp/newstail.rb"
while read -r hash file; do
  grep -F -A1 "/v$version/$file\"" "$tmp/newstail.rb" | grep -F "sha256 \"$hash\""
done < "$dist/SHA256SUMS"
cp "$dist"/*.tar.gz "$tmp"
sed '1s/^/bad/' "$dist/SHA256SUMS" > "$tmp/SHA256SUMS"
if "$script" example "$version" "$tmp" --dry-run > "$tmp/out" 2>"$tmp/error"; then
  exit 1
fi
grep -q 'SHA256SUMS mismatch' "$tmp/error"
test ! -s "$tmp/out"
