"""Builds a version for our own test PCs and signs it with a key that only they trust.

Without --upload, nothing leaves this PC. See docs/adr/0078-test-channel.md."""

import argparse
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from build import DIST, build_system
from release import check_beginning, collect, output, sign
from versions import KERNEL, KEYS, LIST_FILE, ROOT, TEST_CHANNEL, TEST_KEY, current, write_list

# The release on GitHub. It is a pre-release, so it never counts as the latest version.
CHANNEL = "test"
FOLDER = ROOT / "target" / "publish-test"
# Outside of the repository, because every copy of it signs with the same key.
KEY = Path.home() / ".evolos" / "test-channel"
PLACE = ["--repo", "Rothy/EvolOS"]


def make_key(key: Path = KEY) -> Path:
    """It has no passphrase, because whoever has it only reaches our test PCs."""
    if not key.exists():
        key.parent.mkdir(parents=True, exist_ok=True)
        make = ["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "EvolOS test channel", "-f", key]
        subprocess.run(make, check=True)
    return key


def for_test(key: Path) -> dict[str, str]:
    """The maintainers stay trusted, because they sign the list of drivers."""
    lines = KEYS.read_text(encoding="utf-8").splitlines()
    lines.append(key.with_suffix(".pub").read_text(encoding="utf-8").strip())
    known = [line for line in lines if line.startswith("ssh-ed25519 ")]
    return {TEST_KEY: "\n".join(known), TEST_CHANNEL: CHANNEL}


def name_of(moment: float, commit: str) -> tuple[int, str]:
    """The number of minutes only grows, and is higher than that of any version for people."""
    return int(moment) // 60, f"{current()[1]}-test.{commit[:8]}"


def in_order(files: list[Path]) -> list[Path]:
    """The list comes last. Until then, a test PC finds the old one and refuses the new files."""
    parts = sorted((file for file in files if file.suffix != ".zip"), key=lambda file: file.name)
    return sorted(parts, key=lambda file: file.name == LIST_FILE)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upload", action="store_true", help="also put it on GitHub, where everybody can see it")
    arguments = parser.parse_args()
    check_beginning(dict(os.environ), KEYS.read_text(encoding="utf-8"), output("git", "status", "--porcelain"))
    key = make_key()
    trust = for_test(key)
    number, version = name_of(time.time(), output("git", "rev-parse", "HEAD"))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        built = Path(folder) / DIST.name
        build_system(built, None, trust)
        modules = built / "EVOLOS"
        lines = (modules / LIST_FILE).read_text(encoding="utf-8").splitlines()
        names = [line.split()[1] for line in lines if line.startswith("file ")]
        assert KERNEL in names
        text = write_list(modules, names, number, version)
        files = collect(built, FOLDER, sign(text, key, trust[TEST_KEY]), version)
    print(f"EvolOS {version}, number {number}: {len(files)} files in {FOLDER}")
    print(f"For a new test PC: copy the contents of EvolOS-{version}.zip to a FAT32 USB stick.")
    if arguments.upload:
        for file in in_order(files):
            output("gh", "release", "upload", CHANNEL, "--clobber", *PLACE, str(file))
        print(f"Uploaded to the release {CHANNEL}.")


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"ERROR: {error.cmd[0]} failed. {error.stderr or ''}")
