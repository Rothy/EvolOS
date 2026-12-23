"""Boots the kernel with cells that try to break out of their limits."""

import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))

from build import build_folder  # noqa: E402
from fat32 import write_image  # noqa: E402
from qemu import Guest  # noqa: E402

TIMEOUT = 300


def run() -> None:
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        folder = Path(tmp) / "stick"
        folder.mkdir()
        build_folder(folder, {"MANAGER.ELF": "probe"})
        image = Path(tmp) / "stick.img"
        write_image(folder, image)
        for cores in (1, 4):
            guest = Guest(image, Path(tmp), memory_mib=512, cores=cores)
            try:
                guest.expect("PROBE PASSED", TIMEOUT)
                guest.expect_power_off(20)
            except Exception as error:
                print(guest.output)
                sys.exit(f"ERROR with {cores} cores: {error}")
            finally:
                guest.stop()
            attempts = guest.output.count("] [manager] ok ")
            print(f"OK: {attempts} attempts with {cores} cores harmed only the cell itself.")


if __name__ == "__main__":
    run()
