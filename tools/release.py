"""Builds a version of EvolOS, signs it with your key and prepares its release on GitHub.

`ssh-keygen` asks for the passphrase itself. This program never sees it."""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from build import DIST, build_system
from versions import KEYS, LIST_FILE, ROOT, TEST_KEY, TEST_ROOT, current, has_key

# In sdk/release.
PURPOSE = "evolos-update"
FOLDER = ROOT / "target" / "publish"


def sign(file: Path, key: Path, keys: str, purpose: str = PURPOSE) -> bytes:
    """Returns the list with its signature, after checking it like EvolOS does."""
    with tempfile.TemporaryDirectory() as folder:
        text = Path(folder) / file.name
        shutil.copyfile(file, text)
        subprocess.run(["ssh-keygen", "-q", "-Y", "sign", "-f", key, "-n", purpose, text], check=True)
        signature = text.with_name(f"{text.name}.sig")
        trusted = Path(folder) / "trusted"
        lines = [line for line in keys.splitlines() if line.startswith("ssh-ed25519 ")]
        trusted.write_text("".join(f"maintainer {line}\n" for line in lines), encoding="utf-8")
        verify = ["ssh-keygen", "-Y", "verify", "-f", trusted, "-I", "maintainer", "-n", purpose, "-s", signature]
        with text.open("rb") as content:
            if subprocess.run(verify, stdin=content, capture_output=True).returncode:
                sys.exit("EvolOS does not trust this key. Is its line in services/manager/update-keys.pub?")
        return text.read_bytes() + signature.read_bytes().replace(b"\r\n", b"\n")


def collect(built: Path, target: Path, signed: bytes, version: str) -> list[Path]:
    """The files of the release: each part alone for updates, and all of them for a new stick."""
    shutil.rmtree(target, ignore_errors=True)
    target.mkdir(parents=True)
    (target / LIST_FILE).write_bytes(signed)
    for line in signed.decode().splitlines():
        if line.startswith("file "):
            name = line.split()[1]
            shutil.copyfile(built / "EVOLOS" / name, target / name)
    shutil.make_archive(str(target / f"EvolOS-{version}"), "zip", built)
    return sorted(target.iterdir())


def output(*command: str) -> str:
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout.strip()


def check_beginning(environment: dict[str, str], keys: str, changes: str) -> None:
    if TEST_KEY in environment or TEST_ROOT in environment:
        sys.exit(f"{TEST_KEY} and {TEST_ROOT} are only for tests. Remove them first.")
    if not has_key(keys):
        sys.exit("Nobody may sign yet. Put your public key into services/manager/update-keys.pub first.")
    if changes:
        sys.exit("There are changes without a commit. A release has to be a commit that everybody can see.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("key", type=Path, help="your private key, which stays on this PC")
    parser.add_argument("--draft", action="store_true", help="also upload it to GitHub, as a draft that only you see")
    arguments = parser.parse_args()
    keys = KEYS.read_text(encoding="utf-8")
    check_beginning(dict(os.environ), keys, output("git", "status", "--porcelain"))
    number, version = current()
    commit = output("git", "rev-parse", "HEAD")

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        built = Path(folder) / DIST.name
        build_system(built, None)
        print(f"EvolOS {version}, number {number}, commit {commit[:7]}. ssh-keygen asks for your passphrase.", flush=True)
        signed = sign(built / "EVOLOS" / LIST_FILE, arguments.key, keys)
        files = collect(built, FOLDER, signed, version)
    print(f"Signed: {len(files)} files in {FOLDER}")
    if not arguments.draft:
        return
    title = ["--title", f"EvolOS {version}", "--generate-notes"]
    place = ["--repo", "Rothy/EvolOS", "--target", commit]
    print(output("gh", "release", "create", f"v{version}", "--draft", *title, *place, *map(str, files)))
    print("Look at the draft and publish it there. Only then other PCs find it.")


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"ERROR: {error.cmd[0]} failed. {error.stderr or ''}")
