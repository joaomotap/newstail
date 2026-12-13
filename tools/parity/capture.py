"""Decode the Swift CLI's absolute-positioned rows and SGR styles."""
import json
import os
import pty
import re
import select
import signal
import subprocess
import sys
import termios
import unicodedata


def decode(frame, rows, columns):
    grid = []
    for number, line in enumerate(frame.split(b"\033[K")[:-1], 1):
        content = line.split(f"\033[{number};1H".encode())[1].decode()
        cells = []
        style = 0
        for part in re.split(r"(\x1b\[[0-9;]+m)", content):
            if part.startswith("\033"):
                for code in map(int, part[2:-1].split(";")):
                    if code in (0, 22, 27, 39):
                        style &= ~{0:31, 22:3, 27:4, 39:24}[code]
                    else:
                        style |= {1:1, 2:2, 7:4, 36:8, 33:16}[code]
                continue
            for glyph in part:
                if unicodedata.combining(glyph):
                    cells[-1][0] += glyph
                else:
                    cells.append([glyph, style])
                    if unicodedata.east_asian_width(glyph) in "WF":
                        cells.append(["", style])
        grid.append(cells + [[" ", 0]] * (columns - len(cells)))
    assert len(grid) == rows
    return grid


def capture(case, columns=80, rows=24):
    master, slave = pty.openpty()
    termios.tcsetwinsize(slave, (rows, columns))
    env = dict(os.environ, CASE=case, TERM="xterm-256color")
    env.pop("NO_COLOR", None)
    if case == "no_color":
        env["NO_COLOR"] = "1"
    process = subprocess.Popen([sys.argv[1]], stdin=slave, stdout=slave, env=env)
    pending = b""

    def frame():
        nonlocal pending
        for _ in range(rows):
            while pending.count(b"\033[K") < _ + 1:
                if not select.select([master], [], [], 5)[0]:
                    raise RuntimeError((case, process.poll(), pending[-100:]))
                pending += os.read(master, 16384)
        parts = pending.split(b"\033[K", rows)
        pending = parts.pop()
        return decode(b"\033[K".join(parts) + b"\033[K", rows, columns)

    try:
        cells = frame()
        keys = []
        if case != "loading":
            cells = frame()
        if case in ("reader", "resized", "browsing"):
            keys.append("Up" if case == "browsing" else "Enter")
            os.write(master, b"\033[A" if case == "browsing" else b"\r")
            cells = frame()
        if case == "resized":
            rows, columns = 8, 32
            termios.tcsetwinsize(slave, (rows, columns))
            process.send_signal(signal.SIGWINCH)
            cells = frame()
        os.write(master, b"q")
        assert process.wait(timeout=5) == 0
        return dict(case=case, rows=rows, columns=columns, keys=keys,
                    utc="2026-12-12T15:00:00Z", cells=cells)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        os.close(slave)
        os.close(master)


cases = [capture(name) for name in ("following", "browsing", "no_color", "empty",
                                    "loading", "failure", "reader", "resized")]
cases.append(capture("tiny", 30, 4))
cases.extend(capture(f"width{w}", w) for w in (26, 27, 28, 45, 46, 47))
print(json.dumps(cases, ensure_ascii=False, separators=(",", ":")))
