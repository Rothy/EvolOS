"""Checks what is known about old devices and writes the table in upcycling/README.md."""

import argparse
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FOLDER = ROOT / "upcycling"
WAYS = {"on it": "EvolOS on it", "in front": "EvolOS in front of it", "connect": "Connect", "parts": "Use its parts", "open": "Open"}
STATES = {"analysis": "Analysis", "ready to try": "Ready to try", "works": "Works", "not possible": "Not possible"}
EVIDENCE = {"proven", "likely", "unknown"}
MOST_VOLTS = 24
BEGIN, END = "<!-- devices -->\n", "<!-- end -->"


def problems(folder: Path) -> list[str]:
    """What is wrong with the folder of a device."""
    try:
        device = tomllib.loads((folder / "device.toml").read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as error:
        return [f"device.toml cannot be read: {error}"]
    found = [f"{name} is missing" for name in ("README.md", "SOURCES.md") if not (folder / name).exists()]
    for key in ("name", "next"):
        if not isinstance(device.get(key), str) or not device[key].strip():
            found.append(f"{key} is missing")
    for key, allowed in (("way", WAYS), ("state", STATES)):
        if device.get(key) not in allowed:
            found.append(f"{key} has to be one of: {', '.join(allowed)}")
    if device.get("state") == "works" and not (folder / "REPORT.md").exists():
        found.append("only a REPORT.md of a person makes it work")
    volts = device.get("voltage", 0)
    if not isinstance(volts, int | float) or not 0 <= volts <= MOST_VOLTS:
        found.append(f"voltage has to be a direct voltage of at most {MOST_VOLTS}")
    parts = device.get("part", [])
    if not parts:
        found.append("no part is described")
    for part in parts:
        if not part.get("what") or not part.get("name") or part.get("evidence") not in EVIDENCE:
            found.append(f"a part needs what, name and evidence ({', '.join(sorted(EVIDENCE))}): {part}")
    return found


def table(folders: list[Path], base: Path) -> str:
    lines = ["| Device | Way | State | Next |", "|---|---|---|---|"]
    for folder in folders:
        device = tomllib.loads((folder / "device.toml").read_text(encoding="utf-8"))
        cells = [
            f"[{device['name']}]({folder.relative_to(base).as_posix()}/README.md)",
            WAYS[device["way"]], STATES[device["state"]], device["next"],
        ]
        lines.append("| " + " | ".join(cell.replace("|", "\\|") for cell in cells) + " |")
    return "\n".join(lines) + "\n"


def with_table(text: str, new: str) -> str:
    before, rest = text.split(BEGIN)
    _, after = rest.split(END)
    return before + BEGIN + new + END + after


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="change nothing, only say what is wrong")
    only_check = parser.parse_args().check
    folders = sorted(file.parent for file in FOLDER.glob("*/**/device.toml"))
    found = [f"{folder.relative_to(ROOT).as_posix()}: {problem}" for folder in folders for problem in problems(folder)]
    if found:
        sys.exit("\n".join(found))
    guide = FOLDER / "README.md"
    old = guide.read_text(encoding="utf-8")
    new = with_table(old, table(folders, FOLDER))
    if old != new and only_check:
        sys.exit("The table in upcycling/README.md is old. Run: python tools/upcycling.py")
    if old != new:
        guide.write_text(new, encoding="utf-8", newline="\n")
    print(f"OK: {len(folders)} devices")


if __name__ == "__main__":
    main()
