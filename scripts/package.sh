#!/usr/bin/env bash
set -euo pipefail
target=${1:?expected TARGET VERSION}
version=${2:?expected TARGET VERSION}
host=$(rustc -vV | sed -n 's/^host: //p')
[[ $target == "$host" && $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
cargo build --locked --release --target "$target"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "${CARGO_TARGET_DIR:-target}/$target/release/newstail" LICENSE README.md "$tmp/"
name="newstail-$version-$target.tar.gz"
COPYFILE_DISABLE=1 tar -czf "$tmp/$name" -C "$tmp" newstail LICENSE README.md
mkdir "$tmp/check"
tar -xzf "$tmp/$name" -C "$tmp/check"
(
    cd "$tmp/check"
    file newstail
    case "$target" in
        aarch64-apple-darwin) file newstail | grep 'Mach-O.*arm64' ;;
        x86_64-apple-darwin) file newstail | grep 'Mach-O.*x86_64' ;;
        aarch64-unknown-linux-gnu) file newstail | grep 'ELF.*aarch64' ;;
        x86_64-unknown-linux-gnu) file newstail | grep 'ELF.*x86-64' ;;
        *) exit 1 ;;
    esac
    [[ $(./newstail --version) == "newstail $version" ]]
    ./newstail --help | grep 'Usage:'
    python3 - <<'PY'
import fcntl, os, pty, select, struct, subprocess, termios, time

master, slave = pty.openpty()
fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 90, 0, 0))
before = termios.tcgetattr(slave)
env = dict(HOME=os.getcwd(), PATH="", TERM="xterm-256color")
child = subprocess.Popen(["./newstail"], stdin=slave, stdout=slave, stderr=slave, env=env)
try:
    output = bytearray()
    deadline = time.monotonic() + 15
    for marker in (b"Following", b"\x1b[?1049l"):
        while marker not in output:
            if not select.select([master], [], [], max(0, deadline - time.monotonic()))[0]:
                raise RuntimeError(f"missing {marker!r}, output {output!r}")
            output.extend(os.read(master, 8192))
        if marker == b"Following":
            os.write(master, b"q")
    if child.wait(timeout=5) or termios.tcgetattr(slave) != before:
        raise RuntimeError("unclean terminal exit")
finally:
    if child.poll() is None:
        child.kill()
        child.wait()
PY
)
mkdir -p dist
mv "$tmp/$name" dist/
(cd dist && shasum -a 256 "$name" > "$name.sha256")
