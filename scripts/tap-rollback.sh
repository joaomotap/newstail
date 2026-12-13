#!/usr/bin/env bash
# Only a version actually present on the base branch qualifies for rollback.
set -euo pipefail
base=${1:?expected BASE}
file=Formula/newstail.rb
candidate=$(git hash-object "$file")
while read -r commit; do
  if [[ $(git rev-parse --verify "$commit:$file" 2>/dev/null) == "$candidate" ]]; then
    echo "Restoring formula from $commit"
    exit 0
  fi
done < <(git log --first-parent --format=%H "$base" -- "$file")
exit 1
