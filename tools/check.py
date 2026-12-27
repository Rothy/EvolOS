"""Runs every check a change has to pass. GitHub runs the same ones."""

import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import blitz  # noqa: E402
from build import CELL_TARGET, CELLS, INTERPRETER, KERNEL_TARGET, MADE, MODEL, ROOT, find_cargo, host_target  # noqa: E402
from embedded import CHIPS, cargo as firmware, has_compiler  # noqa: E402

HOST = ("actions", "cell", "handbook", "protocol", "saved", "search", "zones", "setup", "kernel", "api", "elements", "views", "script", "view-parts", "driver-files", "made", "catalog", "device", "devices-view", "workshop-view", "secure", "embedded", "parts", "recognize", "cable", "fake-device", INTERPRETER, *CELLS)
VENDORED = ("nr-tensor", "nr-token", "nr-model")
SCRIPTS = ("blitz_test.py", "shared_test.py", "fat32/files_test.py", "qemu/probe_test.py", "qemu/boot_test.py")


def packages(names: tuple[str, ...]) -> list[str]:
    return [part for name in names for part in ("--package", f"evolos-{name}")]


def cargo(*arguments: str) -> None:
    print("cargo", *arguments, flush=True)
    subprocess.run([find_cargo(), *arguments], cwd=ROOT, check=True)


def clippy(target: str, *arguments: str) -> None:
    cargo("clippy", "--locked", "--no-deps", "--target", target, *arguments, "--", "-D", "warnings")


def main() -> None:
    host = host_target()
    cargo("fmt", "--all", "--check")
    clippy(KERNEL_TARGET, "--release", *packages(("boot",)))
    clippy(CELL_TARGET, "--release", *packages((*CELLS, INTERPRETER, MADE, "probe")))
    for chip in CHIPS:
        if has_compiler(chip):
            firmware(chip, "clippy", "--no-deps", "--", "-D", "warnings")
        else:
            print(f"Without the Rust compiler of the manufacturer, the firmware for the {chip} is not checked.", flush=True)
    clippy(host, "--bins", *packages(("cable", "fake-device")))
    clippy(host, "--lib", "--tests", "--examples", *packages(HOST))
    cargo("test", "--locked", "--target", host, "--lib", "--test", "*", *packages(HOST))
    vendored = [part for name in VENDORED for part in ("--package", name)]
    cargo("test", "--locked", "--target", host, *vendored)
    if MODEL.exists():
        # Each of these tests loads the whole model.
        cargo("test", "--locked", "--release", "--target", host, "--lib", *packages(("model",)), "--", "--ignored", "--test-threads=1")
    else:
        print("Without models/MODEL.GGU the real model is not tested.", flush=True)
    blitz.check()
    for script in SCRIPTS:
        subprocess.run([sys.executable, str(ROOT / "tests" / script)], check=True)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"ERROR: failed with code {error.returncode}")
    print("OK: all checks passed.")
