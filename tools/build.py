"""Baut EvolOS und legt den Inhalt des USB-Sticks unter dist/ ab."""

import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-unknown-uefi"
DIST = ROOT / "dist"


def find_cargo() -> str:
    cargo = shutil.which("cargo")
    if cargo:
        return cargo
    name = "cargo.exe" if os.name == "nt" else "cargo"
    fallback = Path.home() / ".cargo" / "bin" / name
    if fallback.exists():
        return str(fallback)
    sys.exit("cargo nicht gefunden. Bitte Rust installieren: https://rustup.rs")


def build() -> Path:
    subprocess.run(
        [find_cargo(), "build", "--release", "--locked", "--target", TARGET],
        cwd=ROOT,
        check=True,
    )
    efi = DIST / "EFI" / "BOOT" / "BOOTX64.EFI"
    efi.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(ROOT / "target" / TARGET / "release" / "evolos-boot.efi", efi)
    return efi


if __name__ == "__main__":
    path = build()
    print(f"Fertig: {path} ({path.stat().st_size // 1024} KB)")
    print(f"Den Ordner EFI aus {DIST} auf einen FAT32-Stick kopieren.")
