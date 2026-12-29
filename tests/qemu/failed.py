"""Shows why a scene has failed."""

import shutil
from pathlib import Path

from build import ROOT
from qemu import Guest

FAILED = ROOT / "target" / "boot-test-failed.png"


def report(guest: Guest, folder: Path, picture: Path) -> None:
    print(guest.output[-6000:])
    if guest.process.poll() is None and guest.has_screen:
        guest.screenshot(folder / picture.name)
        shutil.copyfile(folder / picture.name, picture)
        print(f"The screen: {picture}")
