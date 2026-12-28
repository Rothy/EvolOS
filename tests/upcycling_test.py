"""Checks the folders of old devices, and that wrong ones are refused."""

import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))

import upcycling  # noqa: E402

GOOD = '''name = "Lamp"
way = "in front"
state = "analysis"
next = "Look inside"
voltage = 12

[[part]]
what = "Processor"
name = "Something"
evidence = "likely"
'''
WRONG = {
    "way": ('"in front"', '"magic"'),
    "state": ('"analysis"', '"done"'),
    "REPORT.md": ('"analysis"', '"works"'),
    "at most 24": ("voltage = 12", "voltage = 230"),
    "evidence": ('"likely"', '"sure"'),
    "next is missing": ('"Look inside"', '""'),
    "cannot be read": ("name =", "name"),
}


def main() -> None:
    with tempfile.TemporaryDirectory() as place:
        folder = Path(place) / "maker" / "lamp"
        folder.mkdir(parents=True)
        for name in ("README.md", "SOURCES.md"):
            (folder / name).write_text("Text", encoding="utf-8")
        file = folder / "device.toml"
        file.write_text(GOOD, encoding="utf-8")
        assert upcycling.problems(folder) == []
        assert "[Lamp](maker/lamp/README.md) | EvolOS in front of it" in upcycling.table([folder], Path(place))
        for expected, (old, new) in WRONG.items():
            file.write_text(GOOD.replace(old, new, 1), encoding="utf-8")
            assert any(expected in problem for problem in upcycling.problems(folder)), expected
        file.write_text(GOOD, encoding="utf-8")
        (folder / "SOURCES.md").unlink()
        assert upcycling.problems(folder) == ["SOURCES.md is missing"]
    subprocess.run([sys.executable, str(ROOT / "tools" / "upcycling.py"), "--check"], check=True)
    print("OK: wrong folders of devices are refused.")


if __name__ == "__main__":
    main()
