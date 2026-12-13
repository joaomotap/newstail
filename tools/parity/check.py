import json
from pathlib import Path


def reference_contract():
    cases = json.loads(Path("tests/reference/manifest.json").read_text())
    assert len(cases) > 0 and all(c['cells'] for c in cases)
    expected = {"following", "browsing", "tiny", "no_color", "loading", "empty",
                "failure", "reader", "resized", *(f"width{w}" for w in (26,27,28,45,46,47))}
    assert {c["case"] for c in cases} == expected
    for c in cases:
        assert len(c["cells"]) == c["rows"]
        for row in c["cells"]:
            assert len(row) == c["columns"] and row[-1] == [" ", 0]
            assert all(isinstance(t, str) and 0 <= s < 32 for t, s in row)
    grids = {c["case"]: c["cells"] for c in cases}
    text = {case: "\n".join("".join(t for t, _ in row) for row in grid)
            for case, grid in grids.items()}
    assert "Updated 3:00\u202fPM" in text["following"]
    assert "Cafe\u0301 東京 🚀 Rust" in text["following"]
    assert "Browsing" in text["browsing"]
    assert "Loading headlines…" in text["loading"]
    assert "No headlines available." in text["empty"]
    assert "503" in text["failure"]
    assert "From the feed" in text["reader"] and "From the feed" in text["resized"]
    assert all(s == 0 for row in grids["no_color"] for t, s in row)
    assert any(s & 17 == 17 for row in grids["following"] for t, s in row)
    print(f"{len(cases)} Swift reference cases verified")


if __name__ == "__main__":
    reference_contract()
