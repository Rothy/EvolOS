"""Builds EvolOS Embedded and installs it over a USB cable."""

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import ROOT, compile_package  # noqa: E402

CHIPS = {"esp32c3": "riscv32imc-unknown-none-elf"}
# The bootloader looks for the table here. Without this option, espflash
# puts it right before the first partition.
TABLE = "0x8000"


def find_espflash() -> str:
    found = os.environ.get("ESPFLASH") or shutil.which("espflash")
    if not found:
        sys.exit("espflash not found. Get it from https://github.com/esp-rs/espflash/releases or set ESPFLASH to its path.")
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("chip", choices=CHIPS)
    parser.add_argument("--port", help="such as COM5, needed if several devices are connected")
    parser.add_argument("--forget", action="store_true", help="the device also forgets everything it was told, and its key")
    parser.add_argument("--save", metavar="FILE", help="only write the firmware to a file, for an update over the network")
    options = parser.parse_args()

    espflash = find_espflash()
    folder = compile_package(f"evolos-{options.chip}", CHIPS[options.chip])
    if options.save:
        save = [espflash, "save-image", "--skip-update-check", "--chip", options.chip, str(folder / options.chip), options.save]
        sys.exit(subprocess.run(save).returncode)
    command = [
        espflash, "flash", "--skip-update-check", "--non-interactive", "--chip", options.chip,
        # The one of espflash cannot go back to the old firmware after an update.
        "--bootloader", str(ROOT / "embedded" / options.chip / "bootloader" / "bootloader.bin"),
        "--partition-table", str(ROOT / "embedded" / options.chip / "partitions.csv"),
        "--partition-table-offset", TABLE, "--target-app-partition", "ota_0",
        # Without this, the chip would go on starting an update from the second place.
        "--erase-parts", "otadata,settings" if options.forget else "otadata",
    ]
    if options.port:
        command += ["--port", options.port]
    result = subprocess.run([*command, str(folder / options.chip)], stdin=subprocess.DEVNULL)
    sys.exit(result.returncode)


if __name__ == "__main__":
    main()
