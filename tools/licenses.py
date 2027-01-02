"""Collects the license texts of everything from others that is in the programs of EvolOS.

They come with each stick and each release. The names of the packages are from the lock files, and a package
without a text ends the build. Then put its text into LICENSES/packages.

python tools/licenses.py FOLDER        writes the file, to read it"""

import os
import re
import subprocess
import sys
import tomllib
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import blitz  # noqa: E402
import embedded  # noqa: E402
import firmware  # noqa: E402
import std_cell  # noqa: E402
from build import (  # noqa: E402
    CAMERA, CELL_TARGET, CELLS, INTERPRETER, KERNEL_TARGET, MADE, PLAYER, REMOTE, ROOT, find_cargo,
)
from versions import current  # noqa: E402

FILE = "LICENSES.TXT"
TEXTS = ROOT / "LICENSES"
# For packages that come without their text, each with the name of the package.
PACKAGES = TEXTS / "packages"
# These texts are the same for everybody. Others name the people who wrote the package, so they have to be its own.
GENERAL = {name: f"{name}.txt" for name in ("Apache-2.0", "MPL-2.0")}
IS_TEXT = re.compile(r"(un)?licen[sc]e|copying|copyright|notice", re.IGNORECASE)
IS_CODE = {".rs", ".html", ".toml", ".json", ".py", ".sh"}
# Work of others in the repository that is in no program.
NOT_IN_PROGRAMS = ("website/", "vendor/bootstrap/", "LICENSES/")
LINE = "=" * 100

BEGINNING = """EvolOS {version}

EvolOS is free software. You may use, study, change and share it under the GNU General Public License, version 3
or later. Its interfaces for others are under the Apache License 2.0, its documentation under CC BY 4.0.
It comes without any warranty. Its source code and all details are at https://github.com/Rothy/EvolOS.

EvolOS contains work of others. This file names it, with the address of its source code and its license texts.
The programs of Intel for its Wi-Fi cards have their license in {intel}, and the closed libraries of Espressif in
{firmware} have theirs in {espressif}.

Changed for EvolOS: stylo, in four lines. The change is in tools/blitz.py at the address above.
"""


@dataclass(frozen=True, order=True)
class Package:
    name: str
    version: str
    license: str
    source: str
    folder: Path
    # Packages of a larger project may have their texts in its main folder.
    is_part: bool = False

    def texts(self) -> list[str]:
        files = texts_beside(self.folder)
        if not files and self.is_part:
            files = next(filter(None, map(texts_beside, above(self.folder))), [])
        own = PACKAGES / f"{self.name}.txt"
        if not files and own.exists():
            files = [own]
        if not files:
            files = [TEXTS / GENERAL[name] for name in general(self.license)]
        if not files:
            sys.exit(
                f"{self.name} {self.version} ({self.license}) comes without its license text. "
                f"Take it from {self.source} and save it as LICENSES/packages/{self.name}.txt."
            )
        # A text further below is only for a part that somebody else made.
        return [read(file) for file in files + texts_below(self.folder)]


def general(license: str) -> list[str]:
    """The licenses to follow if their general texts are enough. Of several to choose from, one is enough."""
    for choice in re.split(r" OR |/", license):
        names = choice.split(" AND ")
        if all(name in GENERAL for name in names):
            return names
    return []


def read(file: Path) -> str:
    content = file.read_bytes()
    try:
        text = content.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = content.decode("cp1252")
    return "\n".join(line.rstrip() for line in text.splitlines()).strip("\n\f")


def is_text(name: str) -> bool:
    return bool(IS_TEXT.match(name)) and Path(name).suffix not in IS_CODE


def texts_beside(folder: Path) -> list[Path]:
    return sorted(file for file in folder.iterdir() if is_text(file.name) and file.is_file())


def texts_below(folder: Path) -> list[Path]:
    found = []
    for place, folders, _ in os.walk(folder):
        folders[:] = sorted(name for name in folders if name not in (".git", "target", "tests", "benches", "examples"))
        if Path(place) != folder:
            found += texts_beside(Path(place))
    return found


def above(folder: Path) -> list[Path]:
    """The folders around a package, up to the one of its project."""
    found = []
    for place in folder.parents:
        found.append(place)
        if (place / "Cargo.lock").exists() or (place / ".git").exists():
            return found
    return []


def cargo_home() -> Path:
    return Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")


def from_registry(name: str, version: str) -> Path | None:
    places = (cargo_home() / "registry" / "src").glob(f"*/{name}-{version}")
    return next(places, None)


def from_git(name: str, commit: str) -> Path | None:
    for project in (cargo_home() / "git" / "checkouts").glob(f"*/{commit[:7]}"):
        for manifest in project.rglob("Cargo.toml"):
            if re.search(rf'^name = "{re.escape(name)}"', manifest.read_text(encoding="utf-8"), re.MULTILINE):
                return manifest.parent
    return None


def tree(*arguments: str, cwd: Path = ROOT, more: dict[str, str] | None = None) -> set[Package]:
    """All packages from others in a program. What only helps to build it is not in it."""
    command = [
        find_cargo(), "tree", "--locked", "--edges", "normal,no-proc-macro", "--prefix", "none",
        "--format", "{p}|{l}|{r}|", *arguments,
    ]
    done = subprocess.run(
        command, cwd=cwd, env=os.environ | (more or {}), capture_output=True, text=True, encoding="utf-8",
    )
    if done.returncode:
        sys.exit(f"Cannot list the packages for their licenses.\n{done.stderr}")
    return {found for line in done.stdout.splitlines() if line and (found := package(line))}


def at_commit(repository: str, commit: str) -> str:
    """Where a person can read it. GitHub does not know this address with the ending for Git."""
    return f"{repository.removesuffix('.git')}/tree/{commit}"


def package(line: str) -> Package | None:
    words, license, source, _ = line.split("|")
    name, version, *rest = words.split(" ", 2)
    version = version.removeprefix("v")
    place = rest[0].strip("()") if rest else ""
    if not place:
        source = f"https://crates.io/crates/{name}/{version}"
        folder = from_registry(name, version) or std_cell.library() / "vendor" / f"{name}-{version}"
    elif "#" in place:
        source, commit = re.sub(r"\?[^#]*", "", place).split("#")
        source = at_commit(source, commit)
        folder = from_git(name, commit)
    else:
        folder = Path(place)
        if folder.is_relative_to(blitz.BLITZ):
            source = at_commit(blitz.setting()["repository"], blitz.setting()["commit"])
        elif folder == blitz.STYLO:
            source = f"https://crates.io/crates/{name}/{version}"
        elif folder.is_relative_to(ROOT):
            return None
        else:
            # A part of Rust itself. Most of them have no version of their own.
            version = tomllib.loads((ROOT / "rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]["channel"]
            source = f"https://github.com/rust-lang/rust/tree/{version}/library"
    if folder is None or not folder.exists():
        sys.exit(f"The source of {name} {version} is not on this PC, so its license is not known.")
    # Around Stylo is only our own repository.
    return Package(name, version, license, source, folder, bool(place) and folder != blitz.STYLO)


def packages() -> list[Package]:
    blitz.fetch_blitz()
    blitz.fetch_stylo()
    library = std_cell.library()
    cells = [cell for cell in (*CELLS, INTERPRETER, MADE, *CAMERA, *REMOTE) if cell != PLAYER]
    std = {"more": std_cell.variables()}
    with_std = ("--target", str(std_cell.TARGET), "-Zjson-target-spec", "--features", "cell")
    asked = [
        (("--target", CELL_TARGET, *(f"--package=evolos-{cell}" for cell in cells)), {}),
        (("--target", KERNEL_TARGET, "--package=evolos-boot", "--package=evolos-start"), {}),
        ((*with_std, "--package", f"evolos-{PLAYER}"), std),
        (with_std, std | {"cwd": blitz.PAGE}),
        # The standard library of Rust. It brings its own packages along.
        (
            (
                "--offline", "--manifest-path", str(library / "Cargo.toml"), "--package=std", "--package=panic_abort",
                "--config", "source.crates-io.replace-with='vendored'",
                "--config", f"source.vendored.directory='{(library / 'vendor').as_posix()}'",
                "--target", str(std_cell.TARGET), "-Zjson-target-spec",
            ),
            std,
        ),
    ]
    for chip in embedded.FILES:
        target = ("--target", embedded.CHIPS[chip])
        asked.append(((*target, "--package", embedded.PACKAGE, "--features", chip), {}))
    with ThreadPoolExecutor() as pool:
        found = [pool.submit(tree, *arguments, **more) for arguments, more in asked]
        return sorted(set().union(*(one.result() for one in found)))


def in_repository() -> dict[str, str]:
    """The texts of what others made and what is in our own folders."""
    listed = subprocess.run(
        ["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True,
    ).stdout.splitlines()
    names = [name for name in listed if is_text(Path(name).name) or Path(name).name in ("OFL.txt", "SPLEEN-LICENSE")]
    return {
        name: read(ROOT / name)
        for name in names
        if "/" in name and not name.startswith(NOT_IN_PROGRAMS) and not name.endswith(".md")
    }


def whole_text(found: list[Package]) -> str:
    texts: dict[str, tuple[str, list[str]]] = {}

    def add(owner: str, text: str) -> None:
        # Many packages have the same text with other line breaks.
        owners = texts.setdefault(" ".join(text.split()), (text, []))[1]
        if owner not in owners:
            owners.append(owner)

    add("EvolOS", read(ROOT / "LICENSE"))
    add("EvolOS, interfaces for others", read(TEXTS / "Apache-2.0.txt"))
    add("EvolOS, documentation", read(TEXTS / "CC-BY-4.0.txt"))
    for name, text in in_repository().items():
        add(f"EvolOS, work of others in {Path(name).parent.as_posix()}", text)
    for one in found:
        for text in one.texts():
            add(f"{one.name} {one.version}", text)
    begin = BEGINNING.format(
        version=current()[1], intel=firmware.LICENSE, firmware=", ".join(embedded.FILES.values()),
        espressif=embedded.LICENSE,
    )
    names = "\n".join(f"{one.name} {one.version}, {one.license}, {one.source}" for one in found)
    parts = [f"{LINE}\n{'\n'.join(owners)}\n{LINE}\n\n{text}\n" for text, owners in texts.values()]
    return "\n".join([begin, f"{LINE}\nPackages\n{LINE}\n\n{names}\n", *parts])


def place(folder: Path) -> list[str]:
    """Puts the texts into a folder and returns the name of the file."""
    (folder / FILE).write_text(whole_text(packages()), encoding="utf-8", newline="\n")
    return [FILE]


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    place(Path(sys.argv[1]))
