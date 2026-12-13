#!/usr/bin/env bash
set -euo pipefail
check="$(cd "$(dirname "$0")" && pwd)/tap-rollback.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
git init -q -b main
git config user.name test
git config user.email test@example.com
mkdir Formula
file=Formula/newstail.rb
echo old > "$file"
git add "$file"
git commit -qm old
git switch -qc side
echo unmerged > "$file"
git commit -qam side
git switch -q main
echo current > "$file"
git commit -qam current
git merge -qs ours --no-edit side
base=$(git rev-parse HEAD)
echo old > "$file"
"$check" "$base"
for invalid in unmerged changed; do
  echo "$invalid" > "$file"
  git commit -qam "$invalid"
  if "$check" "$base"; then
    exit 1
  fi
done
