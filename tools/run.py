"""Builds EvolOS and opens it in a QEMU window."""

import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import DIST, build_system  # noqa: E402
from fat32 import write_image  # noqa: E402
from qemu import command  # noqa: E402

ACCELERATORS = {"win32": ("whpx", "tcg"), "darwin": ("tcg",)}


def main() -> None:
    build_system(DIST)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        image = Path(tmp) / "stick.img"
        write_image(DIST, image)
        accelerators = ACCELERATORS.get(sys.platform, ("kvm", "tcg"))
        subprocess.run(
            [
                *command(image, Path(tmp), memory_mib=3072, cores=4, accelerators=accelerators),
                # A tablet lets the pointer enter and leave the window freely.
                "-device", "usb-tablet",
                "-device", "usb-kbd",
                "-nic", "user,model=virtio-net-pci",
                "-serial", "stdio",
                *sys.argv[1:],
            ],
            check=True,
        )


if __name__ == "__main__":
    main()
