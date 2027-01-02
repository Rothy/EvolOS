"""Builds cells whose packages need the standard library of Rust, see sdk/std."""

import os
import subprocess
from pathlib import Path

import turn
from build import ROOT, build_environment, find_cargo

STD = ROOT / "sdk" / "std"
TARGET = STD / "cell-target.json"
# Some libraries are built again whenever `RUSTC_BOOTSTRAP` changes. In one folder, this cell and all others
# would throw away the work of each other in every build.
FOLDER = ROOT / "target" / "std"
# Keeps the part of `std` for a system with one thread and no other help.
FLAGS = (
    '--cfg=getrandom_backend="rdrand"',
    "-Cdefault-linker-libraries=no",
    "-Clink-args=--no-pie",
    "-Clink-args=--image-base=0x8000000000 -z separate-code",
)
ARGUMENTS = (
    "--target", str(TARGET), "-Zjson-target-spec",
    "-Zbuild-std=std,panic_abort", "-Zbuild-std-features=compiler-builtins-mem",
)
# Cargo looks here instead of in the toolchain.
SOURCE_OF_STD = "__CARGO_TESTS_ONLY_SRC_ROOT"


def sysroot() -> Path:
    asked = subprocess.run(["rustc", "--print", "sysroot"], cwd=ROOT, capture_output=True, text=True, check=True)
    return Path(asked.stdout.strip())


def library() -> Path:
    """The source of the standard library."""
    return sysroot() / "lib" / "rustlib" / "src" / "rust" / "library"


def variables() -> dict[str, str]:
    has_source = library().exists()
    if not has_source and SOURCE_OF_STD not in os.environ:
        subprocess.run(["rustup", "component", "add", "rust-src"], cwd=ROOT, check=True)
    # Stable Rust only builds `std` itself with this variable.
    return {"RUSTC_BOOTSTRAP": "1", "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(FLAGS)}


def cargo(order: str, program: str, *more: str, for_test: dict[str, str] | None = None) -> None:
    """For a program of the workspace. Its feature `cell` keeps it out of all other builds."""
    turn.run(
        [
            find_cargo(), order, "--release", "--locked", "--package", f"evolos-{program}", "--bin", program,
            "--features", "cell", "--target-dir", str(FOLDER), *ARGUMENTS, *more,
        ],
        cwd=ROOT,
        env=build_environment(for_test) | variables(),
        check=True,
    )


def build(program: str, for_test: dict[str, str] | None = None) -> Path:
    cargo("build", program, for_test=for_test)
    return FOLDER / TARGET.stem / "release" / program
