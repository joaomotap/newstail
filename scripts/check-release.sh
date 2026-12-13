#!/usr/bin/env bash
set -euo pipefail
cd "${1:?expected DIST VERSION}"
test "$(find . -name '*.tar.gz' | wc -l)" -eq 4
python3 - "${2:?expected DIST VERSION}" <<'PY'
import hashlib, pathlib, re, sys, tarfile

version = sys.argv[1]
if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
    sys.exit("invalid release version")
expected = []
for cpu, macho, elf in (("x86_64", 7, 62), ("aarch64", 12, 183)):
    for platform in ("apple-darwin", "unknown-linux-gnu"):
        path = pathlib.Path(f"newstail-{version}-{cpu}-{platform}.tar.gz")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        expected.append(f"{digest}  {path}")
        with tarfile.open(path, "r:gz") as archive:
            members = archive.getmembers()
            if sorted(m.name for m in members) != ["LICENSE", "README.md", "newstail"] or any(
                not m.isfile() or not m.size for m in members
            ):
                sys.exit(f"{path}: unexpected contents")
            binary = archive.getmember("newstail")
            header = archive.extractfile(binary).read(20)
            # Little-endian Mach-O 64 cputype or ELF64 e_machine.
            if platform == "apple-darwin":
                valid = header[:8] == bytes([207, 250, 237, 254, macho, 0, 0, 1])
            else:
                valid = header.startswith(b"\x7fELF\x02\x01") and header[18:20] == bytes([elf, 0])
            if not valid or not binary.mode & 0o111:
                sys.exit(f"{path}: wrong executable")
if sorted(expected) != sorted(pathlib.Path("SHA256SUMS").read_text().splitlines()):
    sys.exit("SHA256SUMS mismatch")
PY
