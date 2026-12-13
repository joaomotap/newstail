# NewsTail

Read RSS and Atom feeds in a terminal on macOS or Linux. NewsTail follows
new headlines and keeps the latest 50 in memory. Move up to pause following,
press Enter to read, Esc to return, End to follow again and q to quit.

## Install with Homebrew

Run these commands on macOS or Linux.

```sh
brew install joaomotap/tap/newstail
newstail --version
newstail
```

If Homebrew reports an untrusted tap, review the [formula](https://github.com/joaomotap/homebrew-tap/blob/main/Formula/newstail.rb). To trust only NewsTail, run `brew trust --formula joaomotap/tap/newstail` and retry the install.

## Manual installation

Download SHA256SUMS and the matching archive from
`https://github.com/joaomotap/newstail/releases/tag/v1.0.0` into an empty directory.
Choose aarch64 for Apple Silicon or Linux arm64, x86_64 for Intel or AMD.
The following example uses Apple Silicon. On Linux change apple-darwin to
unknown-linux-gnu. Stop if verification fails.

```sh
(
  set -e
  archive=newstail-1.0.0-aarch64-apple-darwin.tar.gz
  awk -v file="$archive" '$2 == file' SHA256SUMS | shasum -a 256 -c -
  tar -xzf "$archive" newstail
  mkdir -p "$HOME/.local/bin"
  install -m 755 newstail "$HOME/.local/bin/newstail"
  "$HOME/.local/bin/newstail" --version
)
```

Add `$HOME/.local/bin` to PATH if needed.

## Read and configure

Run `newstail` in an interactive terminal. Use the mouse wheel or ↑/↓ to move
the selection one headline at a time. Moving back to the newest headline
resumes following. Page Up/Page Down and Home/End also work. Enter opens
the reader, where the wheel scrolls the text. Esc returns to the list.
Click a headline or press o to open it in your browser. Press r to refresh
and q to quit. Mouse controls require a terminal that supports mouse reporting.

Without a saved configuration, NewsTail uses BBC World, NPR News, Slashdot
and Hacker News. Existing configurations keep their feed lists. To add
either new feed to a saved configuration, use the corresponding command.

```sh
newstail add https://rss.slashdot.org/Slashdot/slashdotMain --name Slashdot
newstail add https://news.ycombinator.com/rss --name "Hacker News"
```

### Refresh and highlights

The default refresh interval is 300 seconds. Use a positive whole number of seconds.
Press r to refresh immediately.

```sh
newstail --refresh 30       # Run with a 30-second interval for this session
newstail refresh 60         # Save a 60-second interval and exit
newstail keyword add Rust
newstail keyword add "open source"
newstail keyword list
newstail keyword remove Rust
```

Matching words and phrases appear in bold yellow in headlines. Matches ignore
case and accents and respect word boundaries, so “AI” won't match “Spain”.
Set `NO_COLOR=1` to disable colour.

`newstail config` creates the default TOML file if needed and prints its path
under `$XDG_CONFIG_HOME/newstail` or `~/.config/newstail`. The commands update
`refresh_seconds` and `highlight_keywords` above the first `[[feeds]]` table.
The ticker reloads settings at each refresh. A session override takes priority
until you quit. Use `newstail list` to check feeds and `newstail remove 2` to
remove the second feed.

## Build from source

With stable Rust and a system linker installed, run these from the checkout.

```sh
cargo build --release --locked
./target/release/newstail --help
./target/release/newstail
```

## Release checks

The native CI matrix targets macOS 15 and Ubuntu 24.04 (glibc 2.39), each on
Apple Silicon or Arm64 Linux and on Intel/AMD x86-64. These are the oldest
environments covered by the workflow. Earlier versions and musl are unverified.
The logs record the exact OS and libc versions for each run. The executable
runs independently of Rust, Swift and desktop settings.

To reproduce a release, run `scripts/package.sh TARGET VERSION` on each
matching host using its Rust host triple and the Cargo version without a
leading v. Collect the four tarballs and their native *.tar.gz.sha256 files in dist.

```sh
(cd dist && cat *.tar.gz.sha256 > SHA256SUMS)
scripts/check-release.sh dist 1.0.0
```

Protect version tags and require approval on the GitHub production environment
before enabling releases. Push a tag matching the package version (for example
`v1.0.0`) only after reviewing the reference screen comparisons. The release
workflow reruns native checks and publishes the verified artifacts after approval.

## Prepare the tap

Use `joaomotap/newstail` for the source and `joaomotap/homebrew-tap` for the formula. Before the first release,
copy `scripts/tap-test.yml` to `.github/workflows/test.yml` in the tap. Copy
`scripts/tap-rollback.sh` and `scripts/test-tap-rollback.sh` to the same paths
in the tap, preserving executable permissions. Commit all three on main. Protect main and require all four candidate checks. In the source
repository, restrict the tap environment to approved release tags and store
TAP_TOKEN there. Use a fine-grained token limited to joaomotap/homebrew-tap with
Contents and Pull requests read/write access. The release workflow uses it
only after publication to propose a formula in a separate commit.
Without TAP_TOKEN, download the homebrew-formula artifact from the release
workflow and submit newstail.rb to Formula/ in the tap via a pull request.

Preview locally with `scripts/update-tap.sh joaomotap 1.0.0 dist --dry-run`.
Run `scripts/tap-contract.sh 1.0.0 dist` to check the hashes and tamper
rejection. Review the formula diff and clean install, upgrade and configuration
checks before merging. The first upgrade uses a local 0.0.1 formula pointing
at the candidate archive. After merge, check the clean installation in the
main branch run and confirm `newstail --version` in a fresh shell. If a
release breaks installation, restore Formula/newstail.rb byte for byte from
a known good commit on main and open a rollback PR. CI checks the first-parent
history of the base branch. It creates and edits a config with the known
good candidate, then reinstalls it and compares the config without running
the broken release. After merge, affected users can run `brew update`, then
`brew uninstall joaomotap/tap/newstail` and `brew install joaomotap/tap/newstail`.
Issue a corrected patch release. If no previous version exists, publish a
corrected patch directly.
