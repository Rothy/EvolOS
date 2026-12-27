"""Writes the list of the files that make one version of EvolOS, see docs/adr/0049-updates.md."""

import hashlib
import os
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST_FILE = "EVOLOS.LST"
KERNEL = "KERNEL.EFI"
KEYS = ROOT / "services" / "manager" / "update-keys.pub"
PROTOCOL = ROOT / "sdk" / "protocol" / "src"
# Only tests set them. A build for people never sees them.
TEST_KEY = "EVOLOS_TEST_UPDATE_KEY"
TEST_ROOT = "EVOLOS_TEST_ROOT"


def has_key(keys: str) -> bool:
    return any(line.startswith("ssh-ed25519 ") for line in keys.splitlines())


def gets_updates(environment: dict[str, str]) -> bool:
    return has_key(environment.get(TEST_KEY) or KEYS.read_text(encoding="utf-8"))


def build_environment(for_test: dict[str, str] | None = None) -> dict[str, str]:
    """Without what only tests may set, unless this is a test."""
    clean = {name: value for name, value in os.environ.items() if name not in (TEST_KEY, TEST_ROOT)}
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
    own_number, own_version = current()
    text = list_text([folder / name for name in names], number or own_number, version or own_version)
    target = folder / LIST_FILE
    target.write_text(text, encoding="utf-8", newline="\n")
    return target
