"""Builds EvolOS Embedded, installs it over a USB cable or puts it on the stick of EvolOS."""

import argparse
import hashlib
import io
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import turn  # noqa: E402
from build import ROOT, find_cargo, host_target  # noqa: E402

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
# The chips whose firmware EvolOS brings along, and the names of the files.
FILES = {"esp32c3": "ESP32C3.EFW"}
# The text of the license of the closed parts for Wi-Fi in it.
LICENSE = "ESP.TXT"
ESPFLASH = "https://github.com/esp-rs/espflash/releases/download/v4.7.0"
# The sums are the ones that GitHub names for the files.
ESPFLASH_FILES = {
    ("windows", "amd64"): (
        "espflash-x86_64-pc-windows-msvc.zip",
        "2b10333e4f4f1a26024259b0cc1942ba17f27b3c530621c6111f4c10ac70213e",
    ),
    ("linux", "x86_64"): (
        "espflash-x86_64-unknown-linux-musl.zip",
        "a9bf20c76ab42d0d4330bbc33707c4424d5541f5129149d889dbfa8dab476910",
    ),
    ("linux", "aarch64"): (
        "espflash-aarch64-unknown-linux-musl.zip",
        "a2081c002f6050a287007a93ba01cdd4c9d111181b69d5ddf7bdb71d33841c65",
    ),
    ("darwin", "x86_64"): (
        "espflash-x86_64-apple-darwin.zip",
        "3e3ca415f15f58000d351ca8dd22137c2d04384a8153f65b831553074601ee03",
    ),
    ("darwin", "arm64"): (
        "espflash-aarch64-apple-darwin.zip",
        "4313a4cf3e05036d4e1d8edeef938a11661eb5b9ba5759cabbf48ad4f6fbc180",
    ),
}
TIMEOUT = 60


def find_espflash() -> str:
    return os.environ.get("ESPFLASH") or shutil.which("espflash") or str(download_espflash())


def download_espflash() -> Path:
    computer = (platform.system().lower(), platform.machine().lower())
    if computer not in ESPFLASH_FILES:
        sys.exit("espflash not found. Get it from https://github.com/esp-rs/espflash/releases or set ESPFLASH to its path.")
    name, digest = ESPFLASH_FILES[computer]
    url = f"{ESPFLASH}/{name}"
    program = "espflash.exe" if computer[0] == "windows" else "espflash"
    # A new version gets a new folder.
    target = ROOT / "target" / "espflash" / digest[:16] / program
    if target.exists():
        return target
    print(f"Downloading {url}", flush=True)
    try:
        with urllib.request.urlopen(url, timeout=TIMEOUT) as answer:
            content = answer.read()
    except (urllib.error.URLError, TimeoutError) as error:
        sys.exit(f"Cannot download {url}: {error}. The firmware for microcontrollers needs this program.")
    if hashlib.sha256(content).hexdigest() != digest:
        sys.exit(f"{url} is not the expected file. Please try again.")
    target.parent.mkdir(parents=True, exist_ok=True)
    # Only a whole program gets its name.
    part = target.with_suffix(".part")
    part.write_bytes(zipfile.ZipFile(io.BytesIO(content)).read(program))
    part.chmod(0o755)
    part.replace(target)
    return target


def save(espflash: str, chip: str, program: str, target: str) -> int:
    """Writes the firmware as a device gets it in an update."""
    command = [espflash, "save-image", "--skip-update-check", "--chip", chip, *oldest(chip), program, target]
    return subprocess.run(command).returncode


def oldest(chip: str) -> list[str]:
    # Known as "too old" to the library, but tried on a board.
    return ["--min-chip-rev", "1.0"] if chip == "esp32" else []


def place(folder: Path) -> list[str]:
    """Puts the signed firmware for microcontrollers into a folder and returns the names of the files."""
    espflash = find_espflash()
    for chip in FILES:
        with tempfile.TemporaryDirectory() as temporary:
            image = str(Path(temporary) / "firmware.bin")
            if save(espflash, chip, str(build(chip)), image):
                sys.exit(f"espflash could not write the firmware for the {chip}.")
            subprocess.run(
                [
                    find_cargo(), "run", "--release", "--locked", "--package", "evolos-cable",
                    "--target", host_target(), "--target-dir", str(ROOT / "target"),
                    "--", "pack", image, str(folder),
                ],
                cwd=ROOT,
                check=True,
            )
    shutil.copyfile(ROOT / "LICENSES" / "Apache-2.0.txt", folder / LICENSE)
    return [*FILES.values(), LICENSE]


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
    turn.run([*line, *arguments], cwd=ROOT, env=environment, check=True)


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
    if options.save:
        sys.exit(save(espflash, options.chip, program, options.save))
    folder = ROOT / "embedded" / "espressif"
    layout = [
        # The one of espflash cannot go back to the old firmware after an update.
        "--bootloader", str(folder / "bootloader" / f"{options.chip}.bin"),
        "--partition-table", str(folder / "partitions.csv"),
        "--partition-table-offset", TABLE, "--target-app-partition", "ota_0",
    ]
    if options.save_all:
        whole = [
            espflash, "save-image", "--skip-update-check", "--chip", options.chip, *oldest(options.chip),
            "--merge", "--skip-padding", *layout, program, options.save_all,
        ]
        sys.exit(subprocess.run(whole).returncode)
    command = [
        espflash, "flash", "--skip-update-check", "--non-interactive", "--chip", options.chip, *oldest(options.chip), *layout,
        # Without this, the chip would go on starting an update from the second place.
        "--erase-parts", "otadata,settings" if options.forget else "otadata",
    ]
    if options.port:
        command += ["--port", options.port]
    result = subprocess.run([*command, program], stdin=subprocess.DEVNULL)
    sys.exit(result.returncode)


if __name__ == "__main__":
    main()
