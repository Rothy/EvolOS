"""Signs a small version with a key that is made for this test only, and never reaches GitHub."""

import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

import release  # noqa: E402
from versions import (  # noqa: E402
    KERNEL, LIST_FILE, PAGE, ROOM_TO_GROW, TEST_KEY, check_room, place_bytes, write_list,
)

FILES = {KERNEL: b"kernel", "MANAGER.ELF": b"manager", "CLOCK.ELF": b"clock"}


def make_key(folder: Path, name: str) -> tuple[Path, str]:
    key = folder / name
    subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "test only", "-f", key], check=True)
    return key, key.with_suffix(".pub").read_text(encoding="utf-8")


def make_version(folder: Path) -> Path:
    modules = folder / "EVOLOS"
    modules.mkdir(parents=True)
    for name, content in FILES.items():
        (modules / name).write_bytes(content)
    first = folder / "EFI" / "BOOT" / "BOOTX64.EFI"
    first.parent.mkdir(parents=True)
    first.write_bytes(b"start")
    return write_list(modules, list(FILES), 7, "0.7.0")


def ends(action, *arguments) -> str:
    try:
        action(*arguments)
    except SystemExit as end:
        return str(end)
    raise AssertionError("it went on")


def a_release_has_all_files(folder: Path) -> None:
    key, public = make_key(folder, "maintainer")
    built = folder / "built"
    text = make_version(built)
    signed = release.sign(text, key, f"# Who may sign\n{public}")
    assert signed.startswith(text.read_bytes() + b"-----BEGIN SSH SIGNATURE-----\n")
    files = release.collect(built, folder / "publish", signed, "0.7.0")
    assert {file.name for file in files} == {*FILES, LIST_FILE, "EvolOS-0.7.0.zip"}
    assert (folder / "publish" / LIST_FILE).read_bytes() == signed
    with zipfile.ZipFile(folder / "publish" / "EvolOS-0.7.0.zip") as whole:
        names = {name for name in whole.namelist() if not name.endswith("/")}
        assert names == {"EFI/BOOT/BOOTX64.EFI", f"EVOLOS/{LIST_FILE}", *(f"EVOLOS/{name}" for name in FILES)}
        assert whole.read(f"EVOLOS/{LIST_FILE}") == text.read_bytes()


def a_key_that_evolos_does_not_know_is_refused(folder: Path) -> None:
    key, _ = make_key(folder, "stranger")
    _, public = make_key(folder, "known")
    text = make_version(folder / "strange")
    assert "does not trust" in ends(release.sign, text, key, public)


def a_version_fits_into_its_place(folder: Path) -> None:
    most = place_bytes() - ROOM_TO_GROW
    pages = most // PAGE - 5
    check_room([PAGE] * pages)
    assert "never grow" in ends(check_room, [PAGE] * (pages - 1) + [PAGE + 1])
    make_version(folder / "large")
    with (folder / "large" / "EVOLOS" / "CLOCK.ELF").open("wb") as file:
        file.truncate(most)
    before = (folder / "large" / "EVOLOS" / LIST_FILE).read_bytes()
    assert "never grow" in ends(write_list, folder / "large" / "EVOLOS", list(FILES), 8, "0.8.0")
    assert (folder / "large" / "EVOLOS" / LIST_FILE).read_bytes() == before


def nothing_begins_with_test_keys_or_changes() -> None:
    public = "ssh-ed25519 AAAA maintainer"
    assert TEST_KEY in ends(release.check_beginning, {TEST_KEY: public}, public, "")
    assert "Nobody may sign" in ends(release.check_beginning, {}, "# ssh-ed25519 later", "")
    assert "without a commit" in ends(release.check_beginning, {}, public, " M README.md")
    release.check_beginning({}, public, "")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        a_release_has_all_files(Path(tmp))
        a_key_that_evolos_does_not_know_is_refused(Path(tmp))
        a_version_fits_into_its_place(Path(tmp))
    nothing_begins_with_test_keys_or_changes()
    print("OK: a version is signed, and nobody else can do it.")
