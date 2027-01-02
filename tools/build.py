"""Builds EvolOS and places the USB stick contents in dist/."""

import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

import turn
from firmware import place
from versions import KERNEL, LIST_FILE, build_environment, gets_updates, write_list

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
MODEL = ROOT / "models" / "MODEL.GGU"
KERNEL_TARGET = "x86_64-unknown-uefi"
CELL_TARGET = "x86_64-unknown-linux-musl"
SERVICES = ("manager", "display", "chat", "model", "picker", "network", "fetcher", "storage", "clock", "library", "sharing", "keys", "devices", "automate", "tasks", "workshop", "analysis", "updates", "wifi", "sound", "player", "install")
DRIVERS = tuple(
    tomllib.loads(file.read_text(encoding="utf-8"))["name"]
    for file in sorted((ROOT / "drivers").glob("*/*/driver.toml"))
    # A driver that somebody shared is only a program and not a cell of its own.
    if file.with_name("Cargo.toml").exists()
)
CELLS = SERVICES + DRIVERS
# Runs drivers that are programs. It is the image of many cells and not a cell itself.
INTERPRETER = "driver"
# Shows web pages. `tools/blitz.py` builds it, because it has packages of its own.
PAGE = "page"
# Shows a view that EvolOS made. It is the image of one cell for each open view.
MADE = "made"
# Turns music into sound. Its decoders need the standard library, so `tools/std_cell.py` builds it.
PLAYER = "player"
# A camera has two cells, which only run while a person looks at it.
CAMERA = ("camera", "viewer")
# One sends this screen to another computer, one shows the screen of another one. They only run during a session.
REMOTE = ("remote", "afar")


def find_cargo() -> str:
    cargo = shutil.which("cargo")
    if cargo:
        return cargo
    name = "cargo.exe" if os.name == "nt" else "cargo"
    fallback = Path.home() / ".cargo" / "bin" / name
    if fallback.exists():
        return str(fallback)
    sys.exit("cargo not found. Please install Rust: https://rustup.rs")


def host_target() -> str:
    """The build is set to the kernel, so tools and tests have to name their own target."""
    version = subprocess.run([find_cargo(), "-vV"], capture_output=True, text=True, check=True).stdout
    return next(line.removeprefix("host: ") for line in version.splitlines() if line.startswith("host: "))


def compile_package(
    package: str,
    target: str,
    folder: Path = ROOT / "target",
    *more: str,
    for_test: dict[str, str] | None = None,
) -> Path:
    turn.run(
        [
            find_cargo(), "build", "--release", "--locked", "--package", package,
            "--target", target, "--target-dir", str(folder), *more,
        ],
        cwd=ROOT,
        env=build_environment(for_test),
        check=True,
    )
    return folder / target / "release"


def compile_cell(program: str, for_test: dict[str, str] | None = None) -> Path:
    if program == PLAYER:
        import std_cell

        return std_cell.build(program, for_test)
    if program != PAGE:
        return compile_package(f"evolos-{program}", CELL_TARGET, for_test=for_test) / program
    import blitz

    return blitz.build()


# One turn for all parts. Otherwise a build of another copy could come between any two of them.
@turn.turn("build of the whole system")
def build_system(
    folder: Path,
    model: Path | None = MODEL,
    for_test: dict[str, str] | None = None,
    is_complete: bool = True,
) -> None:
    """Fills a folder with everything a stick needs. It works without a model too. Tests do not need
    the firmware for microcontrollers and the license texts, so their build may leave them out."""
    cells = {f"{cell.upper()}.ELF": cell for cell in (*CELLS, INTERPRETER, PAGE, MADE, *CAMERA, *REMOTE)}
    build_folder(folder, cells, for_test)
    others = place(folder / "EVOLOS")
    if is_complete:
        import embedded
        import licenses

        others += embedded.place(folder / "EVOLOS") + licenses.place(folder / "EVOLOS")
    if gets_updates(build_environment(for_test)):
        write_list(folder / "EVOLOS", [KERNEL, *cells, *others])
    else:
        (folder / "EVOLOS" / LIST_FILE).unlink(missing_ok=True)
    (folder / "EVOLOS" / "MODEL.NRM").unlink(missing_ok=True)
    target = folder / "EVOLOS" / MODEL.name
    if model is None or not model.exists():
        target.unlink(missing_ok=True)
    elif not target.exists() or target.stat().st_mtime_ns != model.stat().st_mtime_ns:
        shutil.copy2(model, target)


@turn.turn("build of the kernel and its cells")
def build_folder(folder: Path, cells: dict[str, str], for_test: dict[str, str] | None = None) -> None:
    """Fills a folder with the kernel and with cells, named by their file name."""
    first = folder / "EFI" / "BOOT" / "BOOTX64.EFI"
    first.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(compile_package("evolos-start", KERNEL_TARGET) / "evolos-start.efi", first)
    modules = folder / "EVOLOS"
    modules.mkdir(exist_ok=True)
    shutil.copyfile(compile_package("evolos-boot", KERNEL_TARGET) / "evolos-boot.efi", modules / KERNEL)
    for file_name, program in cells.items():
        shutil.copyfile(compile_cell(program, for_test), modules / file_name)


if __name__ == "__main__":
    build_system(DIST)
    if not MODEL.exists():
        print("There is no language model yet. Get one with: python tools/model.py")
    print(f"Ready: copy the contents of {DIST} to a FAT32 USB stick.")
