#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 3 && $# != 4 ]] || [[ $# == 4 && $4 != --dry-run ]]; then
  echo 'usage: update-tap.sh OWNER VERSION DIST [--dry-run]' >&2
  exit 2
fi
owner=$1 version=$2 dist=$3
[[ $owner =~ ^[a-zA-Z0-9][a-zA-Z0-9-]*$ ]] || exit 2
"$(dirname "$0")/check-release.sh" "$dist" "$version"

source_url=https://github.com/$owner/newstail
archive() {
  local name="newstail-$version-$1.tar.gz"
  echo "      url \"$source_url/releases/download/v$version/$name\""
  echo "      sha256 \"$(awk -v name="$name" '$2 == name {print $1}' "$dist/SHA256SUMS")\""
}

formula() {
  cat <<RUBY
class Newstail < Formula
  desc "Read RSS and Atom headlines in the terminal"
  homepage "$source_url"
  license "MIT"

  on_macos do
    on_arm do
$(archive aarch64-apple-darwin)
    end
    on_intel do
$(archive x86_64-apple-darwin)
    end
  end

  on_linux do
    on_arm do
$(archive aarch64-unknown-linux-gnu)
    end
    on_intel do
$(archive x86_64-unknown-linux-gnu)
    end
  end

  def install
    bin.install "newstail"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/newstail --version")
    assert_match "BBC World", shell_output("#{bin}/newstail list")
  end
end
RUBY
}

if [[ ${4:-} == --dry-run ]]; then
  formula
  exit
fi

: "${GH_TOKEN:?set a tap-scoped token}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
repo=$owner/homebrew-tap
branch=newstail-$version
tap_git() {
  git -c credential.helper= -c 'credential.helper=!gh auth git-credential' "$@"
}
tap_git clone --depth 1 "https://github.com/$repo.git" "$tmp"
cd "$tmp"
base=$(git branch --show-current)
git switch -c "$branch"
mkdir -p Formula
(cd "$OLDPWD" && formula) > Formula/newstail.rb
git add Formula/newstail.rb
git -c user.name="github-actions[bot]" -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
  commit -m "newstail $version"
tap_git push origin "$branch"
gh pr create --repo "$repo" --base "$base" --head "$branch" \
  --title "newstail $version" --body "Verify installation and upgrade before merging. $source_url/releases/tag/v$version"
