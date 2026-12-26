"""Builds EvolOS and opens it in a QEMU window."""

import argparse
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import DIST, ROOT, build_system  # noqa: E402
from fat32 import read_saved, write_image  # noqa: E402
from qemu import command  # noqa: E402

ACCELERATORS = {"win32": ("whpx", "tcg"), "darwin": ("tcg",)}


# What EvolOS has saved, for the next start. The key of this EvolOS is in it.
KEPT = ROOT / "target" / "kept" / "SAVED"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, epilog="QEMU gets all other options.")
    parser.add_argument("--keep", action="store_true", help="keep settings, models and devices for the next start")
    options, others = parser.parse_known_args()
    build_system(DIST)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        image = Path(tmp) / "stick.img"
        write_image(DIST, image, KEPT if options.keep and KEPT.exists() else None)
        accelerators = ACCELERATORS.get(sys.platform, ("kvm", "tcg"))
        result = subprocess.run(
            [
                *command(image, Path(tmp), memory_mib=3072, cores=4, accelerators=accelerators, keeps=options.keep),
                # A tablet lets the pointer enter and leave the window freely.
                "-device", "usb-tablet",
                "-device", "usb-kbd",
                "-nic", "user,model=virtio-net-pci",
                "-serial", "stdio",
                *others,
            ]
        )
        if options.keep:
            read_saved(image, KEPT)
        sys.exit(result.returncode)


if __name__ == "__main__":
    main()
