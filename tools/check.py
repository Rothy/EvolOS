"""Runs all checks, as GitHub does. With --model, the real model has to answer too."""

import argparse
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import blitz  # noqa: E402
import connector2  # noqa: E402
import std_cell  # noqa: E402
import turn  # noqa: E402
from build import CAMERA, CELL_TARGET, CELLS, INTERPRETER, KERNEL_TARGET, MADE, MODEL, PLAYER, REMOTE, ROOT, find_cargo, host_target  # noqa: E402
from embedded import CHIPS, cargo as firmware, has_compiler  # noqa: E402

HOST = ("actions", "cell", "handbook", "protocol", "random", "release", "saved", "search", "zones", "setup", "kernel", "api", "elements", "views", "script", "view-parts", "system-parts", "driver-files", "made", "catalog", "device", "devices-view", "automation-view", "tasks-view", "player-view", "workshop-view", "analysis-view", "secure", "unit", "embedded", "parts", "recognize", "cable", "fake-device", "ti", "devices-cell", "arriving-cells", "session-cells", INTERPRETER, "remote-sdk", *CAMERA, *REMOTE, *CELLS)
VENDORED = ("nr-tensor", "nr-token", "nr-model")
BOOT = "qemu/boot_test.py"
# What GitHub runs at the same time. First the parts of the boot test with their scenes.
BOOT_PARTS = {"boot-1": ["1/3"], "boot-2": ["2/3"], "boot-3": ["3/3"], "boot": []}
PARTS = (*BOOT_PARTS, "code", "scripts")
SCRIPTS = ("turn_test.py", "website_test.py", "upcycling_test.py", "connector2_test.py", "blitz_test.py", "shared_test.py", "release_test.py", "drivers_test.py", "fat32/files_test.py", "qemu/probe_test.py", BOOT, "qemu/update_test.py")


def packages(names: tuple[str, ...]) -> list[str]:
    return [part for name in names for part in ("--package", f"evolos-{name}")]


def cargo(*arguments: str) -> None:
    print("cargo", *arguments, flush=True)
    turn.run([find_cargo(), *arguments], cwd=ROOT, check=True)


def clippy(target: str, *arguments: str) -> None:
    cargo("clippy", "--locked", "--no-deps", "--target", target, *arguments, "--", "-D", "warnings")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", action="store_true", help="also test the real model, which takes about an hour")
    parser.add_argument("--part", choices=PARTS, help="only the boot test or a third of it, the code, or the other scripts")
    arguments = parser.parse_args()
    if arguments.part in (None, "code"):
        check_code(arguments.model)
    for script in SCRIPTS:
        parts = BOOT_PARTS if script == BOOT else ("scripts",)
        if arguments.part is None or arguments.part in parts:
            scenes = BOOT_PARTS.get(arguments.part, []) if script == BOOT else []
            subprocess.run([sys.executable, str(ROOT / "tests" / script), *scenes], check=True)


def check_code(with_model: bool) -> None:
    if with_model and not MODEL.exists():
        sys.exit("There is no models/MODEL.GGU. Get one with: python tools/model.py")
    host = host_target()
    cargo("fmt", "--all", "--check")
    # Together, they would share the features of their libraries.
    for program in ("start", "boot"):
        clippy(KERNEL_TARGET, "--release", *packages((program,)))
    # The player needs `std`, and the others would get it from its libraries.
    others = [cell for cell in CELLS if cell != PLAYER]
    clippy(CELL_TARGET, "--release", *packages((*others, INTERPRETER, MADE, *CAMERA, *REMOTE, "probe", "flood", "intruder", "reporter", "stuck")))
    std_cell.cargo("clippy", PLAYER, "--no-deps", "--", "-D", "warnings")
    for chip in CHIPS:
        if has_compiler(chip):
            firmware(chip, "clippy", "--no-deps", "--", "-D", "warnings")
        else:
            print(f"Without the Rust compiler of the manufacturer, the firmware for the {chip} is not checked.", flush=True)
    clippy(connector2.TARGET, "--release", *packages(("ti",)))
    clippy(host, "--bins", *packages(("cable", "fake-device")))
    clippy(host, "--lib", "--tests", "--examples", *packages(HOST))
    cargo("test", "--locked", "--target", host, "--lib", "--test", "*", *packages(HOST))
    vendored = [part for name in VENDORED for part in ("--package", name)]
    cargo("test", "--locked", "--target", host, *vendored)
    if with_model:
        # Each of these tests loads the whole model.
        cargo("test", "--locked", "--release", "--target", host, "--lib", *packages(("model",)), "--", "--ignored", "--test-threads=1")
    blitz.check()


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"ERROR: failed with code {error.returncode}")
    print("OK: all checks passed.")
