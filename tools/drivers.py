"""Lists the shared drivers, signs the list with your key and prepares their release on GitHub.

`ssh-keygen` asks for the passphrase itself. This program never sees it."""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from pathlib import Path

from release import check_beginning, output, sign
from shared import REPORT, RESULTS, check_letters
from versions import KEYS, ROOT

FOLDERS = ROOT / "drivers"
BUSES = ("usb", "pci")
FOLDER = ROOT / "target" / "publish-drivers"
# As in sdk/release and services/updates.
LIST_FILE = "DRIVERS.LST"
PURPOSE = "evolos-drivers"
PUBLISHER = "EvolOS"
TAG = "drivers"
LONGEST_LIST = 16 << 10
LONGEST_PROGRAM = 60 << 10
PLACE = ["--repo", "Rothy/EvolOS"]


@dataclass
class Driver:
    file: str
    program: bytes
    lines: list[str]


def driver_in(folder: Path, bus: str = "usb") -> Driver | None:
    """The entry of a driver that is a program for one device at this bus."""
    about = tomllib.loads((folder / "driver.toml").read_text(encoding="utf-8"))
    devices = [match for match in about["match"] if match["bus"] == bus]
    # A driver in Rust is a part of EvolOS and comes with its updates.
    if not devices or not (folder / "program.js").exists():
        return None
    name, version = about["name"], about.get("version", 1)
    if len(devices) > 1:
        sys.exit(f"{name}: its report is about one device, so it can be listed only for one.")
    device = f"{devices[0]['vendor']}:{devices[0]['device']}"
    program = (folder / "program.js").read_text(encoding="utf-8")
    check_letters(program)
    content = program.encode()
    if len(content) > LONGEST_PROGRAM:
        sys.exit(f"{name}: a program from the list has at most {LONGEST_PROGRAM >> 10} KiB.")
    lines = [
        f"driver {name}",
        f"version {version}",
        f"interface {about.get('interface', 1)}",
        f"{bus} {device}",
        f"rights {' '.join(about['rights'])}",
        tested(name, folder / "REPORT.md", device, devices[0]["status"]),
        f"file {len(content)} {hashlib.sha256(content).hexdigest()}",
    ]
    return Driver(f"{name}-{version}.js", content, lines)


def tested(name: str, file: Path, device: str, status: str) -> str:
    """Only a person who used it with this device can say that it works."""
    report = REPORT.fullmatch(file.read_text(encoding="utf-8").rstrip("\n"))
    if not report or f"{report[1]}:{report[2]}" != device or report[4] != RESULTS.get(status):
        sys.exit(f"{name}: REPORT.md and driver.toml do not say the same about this device.")
    return f"tested {report[3]}" if status == "tested" else "untested"


def drivers_in(folder: Path, bus: str = "usb") -> list[Driver]:
    files = sorted(folder.glob("*/driver.toml"))
    return [driver for file in files if (driver := driver_in(file.parent, bus))]


def list_text(drivers: list[Driver], number: int) -> str:
    lines = ["EvolOS drivers 1", f"number {number}", f"publisher {PUBLISHER}"]
    text = "\n".join(lines + [line for driver in drivers for line in driver.lines]) + "\n"
    names = re.findall(r"^driver (.+)$", text, re.MULTILINE)
    if twice := {name for name in names if names.count(name) > 1}:
        sys.exit(f"Several drivers have the name {', '.join(sorted(twice))}.")
    devices = re.findall(rf"^((?:{'|'.join(BUSES)}) .+)$", text, re.MULTILINE)
    if twice := {device for device in devices if devices.count(device) > 1}:
        sys.exit(f"Several drivers are for the device {', '.join(sorted(twice))}. EvolOS could not choose.")
    return text


def number() -> int:
    return tomllib.loads((ROOT / "release.toml").read_text(encoding="utf-8"))["drivers"]["number"]


def programs(text: str) -> dict[str, str]:
    """What stands behind each name and version of a list."""
    entries = re.findall(r"^driver (\S+)\nversion (\d+)\n(?:(?!driver ).*\n)*?file (.+)$", text, re.MULTILINE)
    return {f"{name}-{version}.js": file for name, version, file in entries}


def check_next(before: str, after: str) -> None:
    """EvolOS refuses an older list, and one name must never mean two programs."""
    old, new = (int(re.search(r"^number (\d+)$", text, re.MULTILINE)[1]) for text in (before, after))
    if new <= old:
        sys.exit(f"The published list has the number {old}. Raise the one for drivers in release.toml.")
    known = programs(before)
    for name, file in programs(after).items():
        if known.get(name, file) != file:
            sys.exit(f"{name} is published with another content. Raise `version` in its driver.toml.")


def write(target: Path, drivers: list[Driver], signed: bytes) -> list[Path]:
    """The programs first and the list last, in the order in which they are uploaded."""
    shutil.rmtree(target, ignore_errors=True)
    target.mkdir(parents=True)
    for driver in drivers:
        (target / driver.file).write_bytes(driver.program)
    (target / LIST_FILE).write_bytes(signed)
    return [target / driver.file for driver in drivers] + [target / LIST_FILE]


def published() -> str | None:
    """The list on GitHub, or `None` if there is no release for drivers yet."""
    releases = json.loads(output("gh", "release", "list", *PLACE, "--limit", "1000", "--json", "tagName"))
    if TAG not in (release["tagName"] for release in releases):
        return None
    with tempfile.TemporaryDirectory() as folder:
        output("gh", "release", "download", TAG, *PLACE, "--pattern", LIST_FILE, "--dir", folder)
        return (Path(folder) / LIST_FILE).read_text(encoding="utf-8")


def upload(files: list[Path], is_first: bool) -> None:
    if is_first:
        about = "Drivers that EvolOS loads when a person asks for them. Nobody has to download them here."
        title = ["--title", "Drivers for EvolOS", "--notes", about, "--target", output("git", "rev-parse", "HEAD")]
        # A prerelease is never the latest version of EvolOS.
        print(output("gh", "release", "create", TAG, "--draft", "--prerelease", *title, *PLACE, *map(str, files)))
        print("Look at the draft and publish it there as a pre-release. Only then other PCs find the drivers.")
        return
    *programs_first, list_last = map(str, files)
    for file in (programs_first, [list_last]):
        output("gh", "release", "upload", TAG, "--clobber", *PLACE, *file)
    print("Uploaded. If the release is published, other PCs find the new list from now on.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("key", type=Path, help="your private key, which stays on this PC")
    parser.add_argument("--upload", action="store_true", help="also upload them to GitHub: first as a draft, later at once for everybody")
    arguments = parser.parse_args()
    keys = KEYS.read_text(encoding="utf-8")
    check_beginning(dict(os.environ), keys, output("git", "status", "--porcelain"))
    drivers = [driver for bus in BUSES for driver in drivers_in(FOLDERS / bus, bus)]
    if not drivers:
        sys.exit("There is no shared driver in drivers/usb or drivers/pci yet.")
    text = list_text(drivers, number())
    before = published() if arguments.upload else None
    if before:
        check_next(before, text)

    print(text, "ssh-keygen asks for your passphrase.", sep="\n", flush=True)
    with tempfile.TemporaryDirectory() as folder:
        file = Path(folder) / LIST_FILE
        file.write_text(text, encoding="utf-8", newline="\n")
        signed = sign(file, arguments.key, keys, PURPOSE)
    if len(signed) > LONGEST_LIST:
        sys.exit(f"The list has more than {LONGEST_LIST >> 10} KiB, and EvolOS reads no longer one.")
    files = write(FOLDER, drivers, signed)
    print(f"Signed: {len(files)} files in {FOLDER}")
    if arguments.upload:
        upload(files, before is None)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"ERROR: {error.cmd[0]} failed. {error.stderr or ''}")
