"""Builds EvolOS Embedded and installs it over a USB cable."""

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import ROOT, find_cargo  # noqa: E402

PACKAGE = "evolos-espressif"
CHIPS = {
    "esp32": "xtensa-esp32-none-elf",
    "esp32c3": "riscv32imc-unknown-none-elf",
}
# The normal Rust compiler does not know these processors. The one of the
# manufacturer does, see embedded/README.md.
OWN_COMPILER = {"esp32"}
# The bootloader looks for the table here. Without this option, espflash
# puts it right before the first partition.
TABLE = "0x8000"


def find_espflash() -> str:
    found = os.environ.get("ESPFLASH") or shutil.which("espflash")
    if not found:
        sys.exit("espflash not found. Get it from https://github.com/esp-rs/espflash/releases or set ESPFLASH to its path.")
    return found


def has_compiler(chip: str) -> bool:
    if chip not in OWN_COMPILER:
        return True
    rustup = shutil.which("rustup")
    listed = rustup and subprocess.run([rustup, "toolchain", "list"], capture_output=True, text=True).stdout
    return any(line.split()[0] == "esp" for line in (listed or "").splitlines() if line.strip())


def cargo(chip: str, command: str, *arguments: str) -> None:
    """Runs a command of cargo for the firmware of this chip."""
    environment = dict(os.environ)
    line = [
        find_cargo(), command, "--release", "--locked", "--package", PACKAGE, "--features", chip,
        "--target", CHIPS[chip], "--target-dir", str(ROOT / "target"),
    ]
    if chip in OWN_COMPILER:
        environment["RUSTUP_TOOLCHAIN"] = "esp"
        line.append("-Zbuild-std=core,alloc")
    if chip == "esp32":
        # The library supports only 3.0 and newer without this. What is known
        # about older ones is in embedded/espressif/SOURCES.md.
        environment["ESP_HAL_CONFIG_MIN_CHIP_REVISION"] = "100"
    subprocess.run([*line, *arguments], cwd=ROOT, env=environment, check=True)


def build(chip: str) -> Path:
    if not has_compiler(chip):
        sys.exit(f"The {chip} needs the Rust compiler of its manufacturer, see embedded/README.md.")
    cargo(chip, "build")
    return ROOT / "target" / CHIPS[chip] / "release" / PACKAGE


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("chip", choices=CHIPS)
    parser.add_argument("--port", help="such as COM5, needed if several devices are connected")
    parser.add_argument("--forget", action="store_true", help="the device also forgets everything it was told, and its key")
    parser.add_argument("--save", metavar="FILE", help="only write the firmware to a file, for an update over the network")
    parser.add_argument("--save-all", metavar="FILE", help="write all that a new board needs to a file, for the command replace of the tool for the cable")
    parser.add_argument("--built", metavar="FILE", type=Path, help="use what another computer has built")
    options = parser.parse_args()

    espflash = find_espflash()
    program = str(options.built or build(options.chip))
    # Known as "too old" to the library, but tried on a board.
    oldest = ["--min-chip-rev", "1.0"] if options.chip == "esp32" else []
    if options.save:
        save = [espflash, "save-image", "--skip-update-check", "--chip", options.chip, *oldest, program, options.save]
        sys.exit(subprocess.run(save).returncode)
    folder = ROOT / "embedded" / "espressif"
    layout = [
        # The one of espflash cannot go back to the old firmware after an update.
        "--bootloader", str(folder / "bootloader" / f"{options.chip}.bin"),
        "--partition-table", str(folder / "partitions.csv"),
        "--partition-table-offset", TABLE, "--target-app-partition", "ota_0",
    ]
    if options.save_all:
        save = [
            espflash, "save-image", "--skip-update-check", "--chip", options.chip, *oldest,
            "--merge", "--skip-padding", *layout, program, options.save_all,
        ]
        sys.exit(subprocess.run(save).returncode)
    command = [
        espflash, "flash", "--skip-update-check", "--non-interactive", "--chip", options.chip, *oldest, *layout,
        # Without this, the chip would go on starting an update from the second place.
        "--erase-parts", "otadata,settings" if options.forget else "otadata",
    ]
    if options.port:
        command += ["--port", options.port]
    result = subprocess.run([*command, program], stdin=subprocess.DEVNULL)
    sys.exit(result.returncode)


if __name__ == "__main__":
    main()
