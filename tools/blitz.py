"""Builds the cell that shows web pages, and moves its engine Blitz to another version.

python tools/blitz.py                  builds the cell
python tools/blitz.py check            also checks and tests it
python tools/blitz.py update [NAME]    takes the newest or a named commit or tag, builds and tests
"""

import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tomllib
from pathlib import Path
from urllib.request import Request, urlopen

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import ROOT, find_cargo, host_target  # noqa: E402

PAGE = ROOT / "views" / "page"
SETTING = PAGE / "blitz.toml"
# Everything that is fetched or built for this cell.
WORK = ROOT / "target" / "page"
BLITZ = WORK / "blitz"
STYLO = WORK / "stylo"
PROGRAM = WORK / "page.elf"
RECORD = WORK / "page.json"
OUTPUT = WORK / "build"
# These have to fit the version of Blitz.
SHARED = ("anyrender", "anyrender_vello_cpu", "keyboard-types", "parley", "peniko")
# Stylo names wasm32 where it means every system without threads.
STYLO_PLACE = "global_style_data.rs"
STYLO_OLD = '#[cfg(all(target_arch = "wasm32", not(feature = "gecko")))]'
STYLO_NEW = '#[cfg(not(any(all(unix, not(target_arch = "wasm32")), windows, feature = "gecko")))]'
STYLO_TIMES = 4
# Keeps the part of `std` for a system with one thread and no other help.
CELL_FLAGS = (
    '--cfg=getrandom_backend="rdrand"',
    "-Cdefault-linker-libraries=no",
    "-Clink-args=--no-pie",
    "-Clink-args=--image-base=0x8000000000 -z separate-code",
)
# Cargo looks here instead of in the toolchain.
SOURCE_OF_STD = "__CARGO_TESTS_ONLY_SRC_ROOT"
CELL_ARGUMENTS = (
    "--bin", "page", "--features", "cell", "--target", "cell-target.json", "-Zjson-target-spec",
    "-Zbuild-std=std,panic_abort", "-Zbuild-std-features=compiler-builtins-mem",
)


def git(*arguments: str) -> str:
    return subprocess.run(["git", *arguments], capture_output=True, text=True, check=True).stdout.strip()


def setting() -> dict[str, str]:
    return tomllib.loads(SETTING.read_text(encoding="utf-8"))


def fetch_blitz() -> None:
    wanted = setting()
    if not (BLITZ / ".git").exists():
        BLITZ.mkdir(parents=True, exist_ok=True)
        git("init", "--quiet", str(BLITZ))
    elif git("-C", str(BLITZ), "status", "--porcelain"):
        sys.exit(f"{BLITZ} has changes. Move them away, the build only takes what is in the repository of Blitz.")
    if (BLITZ / ".git" / "HEAD").read_text(encoding="utf-8").strip() == wanted["commit"]:
        return
    print("Fetching Blitz", wanted["commit"], flush=True)
    git("-C", str(BLITZ), "fetch", "--quiet", "--depth", "1", wanted["repository"], wanted["commit"])
    git("-C", str(BLITZ), "-c", "advice.detachedHead=false", "checkout", "--quiet", "--detach", wanted["commit"])


def fetch_stylo() -> None:
    """Takes the version that Blitz was tested with and changes four lines."""
    lock = tomllib.loads((BLITZ / "Cargo.lock").read_text(encoding="utf-8"))
    version, checksum = next(
        (one["version"], one["checksum"]) for one in lock["package"] if one["name"] == "stylo"
    )
    mark = STYLO / "evolos.txt"
    is_ready = f"{checksum} {STYLO_NEW}"
    if mark.exists() and mark.read_text(encoding="utf-8") == is_ready:
        return
    print("Fetching Stylo", version, flush=True)
    address = f"https://static.crates.io/crates/stylo/stylo-{version}.crate"
    with urlopen(Request(address, headers={"User-Agent": "EvolOS build"}), timeout=60) as answer:
        archive = answer.read()
    if hashlib.sha256(archive).hexdigest() != checksum:
        sys.exit(f"{address} is not the file that Blitz names.")
    shutil.rmtree(STYLO, ignore_errors=True)
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as files:
        files.extractall(WORK, filter="data")
    (WORK / f"stylo-{version}").rename(STYLO)
    (STYLO / STYLO_PLACE).write_text(changed(STYLO, version), encoding="utf-8", newline="\n")
    mark.write_text(is_ready, encoding="utf-8")


def changed(stylo: Path, version: str) -> str:
    place = stylo / STYLO_PLACE
    text = place.read_text(encoding="utf-8") if place.exists() else ""
    found = text.count(STYLO_OLD)
    if found != STYLO_TIMES:
        sys.exit(
            f"Stylo {version} has {found} instead of {STYLO_TIMES} places for our change in {STYLO_PLACE}. "
            "Look whether it still needs the change, then correct tools/blitz.py."
        )
    return text.replace(STYLO_OLD, STYLO_NEW)


def sysroot() -> Path:
    asked = subprocess.run(["rustc", "--print", "sysroot"], cwd=ROOT, capture_output=True, text=True, check=True)
    return Path(asked.stdout.strip())


def environment(**more: str) -> dict[str, str]:
    """On Windows with the GNU tools, a package needs `dlltool`, and `llvm-ar` can do its work."""
    variables = os.environ | {"CARGO_TARGET_DIR": str(OUTPUT)} | more
    host = host_target()
    if host.endswith("windows-gnu"):
        tool = WORK / "bin" / "dlltool.exe"
        if not tool.exists():
            subprocess.run(["rustup", "component", "add", "llvm-tools"], cwd=ROOT, check=True)
            tool.parent.mkdir(exist_ok=True)
            shutil.copyfile(sysroot() / "lib" / "rustlib" / host / "bin" / "llvm-ar.exe", tool)
        variables["PATH"] = str(tool.parent) + os.pathsep + variables["PATH"]
    return variables


def for_cell() -> dict[str, str]:
    has_source = (sysroot() / "lib" / "rustlib" / "src" / "rust" / "library").exists()
    if not has_source and SOURCE_OF_STD not in os.environ:
        subprocess.run(["rustup", "component", "add", "rust-src"], cwd=ROOT, check=True)
    # Stable Rust only builds `std` itself with this variable.
    return environment(RUSTC_BOOTSTRAP="1", CARGO_ENCODED_RUSTFLAGS="\x1f".join(CELL_FLAGS))


def cargo(*arguments: str, variables: dict[str, str]) -> None:
    print("cargo", *arguments, flush=True)
    subprocess.run([find_cargo(), *arguments], cwd=PAGE, env=variables, check=True)


def digest(files: list[Path]) -> dict[str, str]:
    return {
        file.relative_to(ROOT).as_posix(): hashlib.sha256(file.read_bytes()).hexdigest()
        for file in sorted(files)
        if file.exists()
    }


def own_files() -> set[Path]:
    files = {file for file in PAGE.rglob("*") if file.is_file() and file.suffix not in (".md", ".pyc")}
    return files | {ROOT / "rust-toolchain.toml", Path(__file__).resolve()}


def used_files() -> set[Path]:
    """What the compiler has read, without what was fetched."""
    listed = (OUTPUT / "cell-target" / "release" / "page.d").read_text(encoding="utf-8")
    names = listed.split(": ", 1)[1].strip()
    files = {Path(name.replace("\\ ", " ")) for name in re.split(r"(?<!\\) ", names)}
    files = {file for file in files if file.is_relative_to(ROOT) and not file.is_relative_to(ROOT / "target")}
    manifests = {folder / "Cargo.toml" for file in files for folder in file.parents if folder.is_relative_to(ROOT)}
    return files | {file for file in manifests if file.exists()}


def record() -> dict:
    """What the finished program was built from, if it is still the same."""
    if not PROGRAM.exists() or not RECORD.exists():
        return {}
    before = json.loads(RECORD.read_text(encoding="utf-8"))
    files = {ROOT / name for name in before["files"]} | own_files()
    return before if digest(list(files)) == before["files"] else {}


def save_record(is_checked: bool, files: dict[str, str]) -> None:
    RECORD.write_text(json.dumps({"is_checked": is_checked, "files": files}, indent=1), encoding="utf-8")


def build() -> Path:
    """Takes minutes the first time, so an unchanged program is not built again."""
    if record():
        return PROGRAM
    fetch_blitz()
    fetch_stylo()
    before = digest(list(own_files()))
    cargo("build", "--release", "--locked", *CELL_ARGUMENTS, variables=for_cell())
    shutil.copyfile(OUTPUT / "cell-target" / "release" / "page", PROGRAM)
    save_record(False, digest(list(own_files() | used_files())) | before)
    return PROGRAM


def check() -> None:
    build()
    known = record()
    if known.get("is_checked"):
        print("The cell for web pages is unchanged since its last check.", flush=True)
        return
    fetch_blitz()
    fetch_stylo()
    host = host_target()
    cargo("fmt", "--check", variables=environment())
    cargo("clippy", "--release", "--locked", "--no-deps", *CELL_ARGUMENTS, "--", "-D", "warnings", variables=for_cell())
    cargo("clippy", "--locked", "--no-deps", "--target", host, "--lib", "--tests", "--", "-D", "warnings", variables=environment())
    cargo("test", "--locked", "--target", host, "--lib", variables=environment())
    save_record(True, known["files"])


def take_versions() -> None:
    """Uses the same versions of the shared packages as Blitz itself."""
    wanted = tomllib.loads((BLITZ / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["dependencies"]
    manifest = PAGE / "Cargo.toml"
    text = manifest.read_text(encoding="utf-8")
    for name in SHARED:
        version = wanted[name] if isinstance(wanted[name], str) else wanted[name]["version"]
        text, found = re.subn(rf'(?m)^({name} = (?:\{{ version = )?")[^"]+', rf"\g<1>{version}", text)
        if found != 1:
            sys.exit(f"{manifest} does not name {name} once.")
    manifest.write_text(text, encoding="utf-8", newline="\n")


def commit_of(repository: str, branch: str, name: str | None) -> str:
    """The commit of a tag, or the newest one of the branch."""
    if name and re.fullmatch(r"[0-9a-f]{40}", name):
        return name
    place = f"refs/tags/{name}" if name else f"refs/heads/{branch}"
    # A tag with a message is an object of its own, and ^{} is its commit.
    lines = git("ls-remote", repository, place, place + "^{}").splitlines()
    found = {line.split()[1]: line.split()[0] for line in lines}
    if place not in found:
        sys.exit(f"{repository} has no {place}. A commit needs all of its 40 characters.")
    return found.get(place + "^{}", found[place])


def update(name: str | None) -> None:
    before = setting()
    commit = commit_of(before["repository"], before["branch"], name)
    if commit == before["commit"]:
        print("Blitz is already at", commit)
        return
    files = {file: file.read_bytes() for file in (SETTING, PAGE / "Cargo.toml", PAGE / "Cargo.lock")}
    try:
        text = SETTING.read_text(encoding="utf-8").replace(before["commit"], commit)
        SETTING.write_text(text, encoding="utf-8", newline="\n")
        fetch_blitz()
        fetch_stylo()
        take_versions()
        cargo("update", "--workspace", variables=environment())
        check()
    except BaseException:
        for file, content in files.items():
            file.write_bytes(content)
        print("Nothing was changed.", file=sys.stderr)
        raise
    print(f"Blitz moved from {before['commit']} to {commit}")


def main() -> None:
    match sys.argv[1:]:
        case []:
            program = build()
            print(f"{program} has {program.stat().st_size / 2**20:.1f} MiB")
        case ["check"]:
            check()
        case ["update", *name] if len(name) < 2:
            update(*name or [None])
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"ERROR: {error}\n{error.stderr or ''}")
