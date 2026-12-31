"""Writes the list of the files that make one version of EvolOS, see docs/adr/0049-updates.md."""

import hashlib
import os
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST_FILE = "EVOLOS.LST"
KERNEL = "KERNEL.EFI"
KEYS = ROOT / "services" / "manager" / "update-keys.pub"
PROTOCOL = ROOT / "sdk" / "protocol" / "src"
PLACE = ROOT / "sdk" / "release" / "src" / "place.rs"
# As in PLACE.
HEAD_BYTES, PAGE = 20480, 4096
# The places on the sticks of people never grow, but the programs do.
ROOM_TO_GROW = 16 << 20
# Only tests set them. A build for people never sees them.
TEST_KEY = "EVOLOS_TEST_UPDATE_KEY"
TEST_ROOT = "EVOLOS_TEST_ROOT"
# The release with the newest version for our own test PCs, see docs/adr/0078-test-channel.md.
TEST_CHANNEL = "EVOLOS_TEST_CHANNEL"
# How many seconds the minutes of automations have.
TEST_MINUTE = "EVOLOS_TEST_MINUTE"
ONLY_TESTS = (TEST_KEY, TEST_ROOT, TEST_CHANNEL, TEST_MINUTE)


def has_key(keys: str) -> bool:
    return any(line.startswith("ssh-ed25519 ") for line in keys.splitlines())


def gets_updates(environment: dict[str, str]) -> bool:
    return has_key(environment.get(TEST_KEY) or KEYS.read_text(encoding="utf-8"))


def build_environment(for_test: dict[str, str] | None = None) -> dict[str, str]:
    """Without what only tests may set, unless this is a test."""
    clean = {name: value for name, value in os.environ.items() if name not in ONLY_TESTS}
    return clean | (for_test or {})


def messages() -> str:
    """Cells of two versions with the same word here say the same things to each other."""
    digest = hashlib.sha256()
    for file in sorted(PROTOCOL.rglob("*.rs")):
        digest.update(file.relative_to(PROTOCOL).as_posix().encode() + b"\0")
        digest.update(file.read_bytes().replace(b"\r\n", b"\n") + b"\0")
    source = (PROTOCOL / "lib.rs").read_text(encoding="utf-8")
    version = re.search(r"^pub const VERSION: u32 = (\d+);", source, re.MULTILINE)[1]
    return f"{version}.{digest.hexdigest()[:16]}"


def place_bytes() -> int:
    source = PLACE.read_text(encoding="utf-8")
    return int(re.search(r"^pub const PLACE_BYTES: usize = (\d+) << 20;", source, re.MULTILINE)[1]) << 20


def check_room(sizes: list[int]) -> None:
    """EvolOS on the sticks of people refuses a version that is larger than its place."""
    whole = HEAD_BYTES + sum(-(-size // PAGE) * PAGE for size in sizes)
    most = place_bytes() - ROOM_TO_GROW
    if whole > most:
        sys.exit(
            f"This version takes {whole / 2**20:.1f} MB, but at most {most >> 20} MB are allowed. Every stick "
            f"has places of {place_bytes() >> 20} MB for updates, which never grow, and {ROOM_TO_GROW >> 20} MB "
            "of them stay free for later versions. Make the programs smaller, see docs/adr/0049-updates.md."
        )


def list_text(files: list[Path], number: int, version: str) -> str:
    lines = ["EvolOS list 1", f"number {number}", f"version {version}", f"messages {messages()}"]
    for file in sorted(files, key=lambda file: file.name):
        content = file.read_bytes()
        lines.append(f"file {file.name} {len(content)} {hashlib.sha256(content).hexdigest()}")
    return "\n".join(lines) + "\n"


def current() -> tuple[int, str]:
    release = tomllib.loads((ROOT / "release.toml").read_text(encoding="utf-8"))
    return release["number"], release["version"]


def write_list(folder: Path, names: list[str], number: int | None = None, version: str | None = None) -> Path:
    """Describes the files with these names in a folder, and puts the list beside them."""
    check_room([(folder / name).stat().st_size for name in names])
    own_number, own_version = current()
    text = list_text([folder / name for name in names], number or own_number, version or own_version)
    target = folder / LIST_FILE
    target.write_text(text, encoding="utf-8", newline="\n")
    return target
