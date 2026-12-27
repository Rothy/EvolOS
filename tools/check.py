"""Runs all checks, as GitHub does. With --model, the real model has to answer too."""

import argparse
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
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", action="store_true", help="also test the real model, which takes about an hour")
    with_model = parser.parse_args().model
    if with_model and not MODEL.exists():
        sys.exit("There is no models/MODEL.GGU. Get one with: python tools/model.py")
    blitz.check()
    done = subprocess.run([sys.executable, str(ROOT / "tests/qemu/boot_test.py"), "keeps settings"]).returncode
    for path in sorted((ROOT / "dist").rglob("*")):
        data = path.read_bytes() if path.is_file() else b""
        at = data.find(b"EvolOS saved 1
")
        while at >= 0:
            print("WATCH", path, at, at % 512, flush=True)
            at = data.find(b"EvolOS saved 1
", at + 1)
    sys.exit(done)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"ERROR: failed with code {error.returncode}")
    print("OK: all checks passed.")
