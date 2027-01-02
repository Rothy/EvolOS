"""Signs a small version with a key that is made for this test only, and never reaches GitHub.
Also looks whether everything from others in the programs has its license text."""

import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

import licenses  # noqa: E402
import release  # noqa: E402
import test_channel  # noqa: E402
from versions import (  # noqa: E402
    KERNEL, KEYS, LIST_FILE, PAGE, ROOM_TO_GROW, TEST_CHANNEL, TEST_KEY, check_room, place_bytes, write_list,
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
    assert TEST_CHANNEL in ends(release.check_beginning, {TEST_CHANNEL: "test"}, public, "")
    assert "Nobody may sign" in ends(release.check_beginning, {}, "# ssh-ed25519 later", "")
    assert "without a commit" in ends(release.check_beginning, {}, public, " M README.md")
    release.check_beginning({}, public, "")


def a_test_pc_trusts_one_more_key(folder: Path) -> None:
    """People never trust the key for tests. A test PC still takes the published drivers."""
    key = test_channel.make_key(folder / "keys" / "channel")
    assert test_channel.make_key(key) == key, "it stays the same"
    public = key.with_suffix(".pub").read_text(encoding="utf-8").strip()
    maintainers = KEYS.read_text(encoding="utf-8")
    assert public not in maintainers
    trusted = test_channel.for_test(key)[TEST_KEY]
    assert public in trusted.splitlines()
    assert all(line in trusted for line in maintainers.splitlines() if line.startswith("ssh-ed25519 "))
    text = make_version(folder / "test-version")
    assert release.sign(text, key, trusted).startswith(text.read_bytes())
    assert "does not trust" in ends(release.sign, text, key, maintainers)


def test_versions_only_grow() -> None:
    first, name = test_channel.name_of(60 * 30_000_000, "0123456789abcdef")
    later, _ = test_channel.name_of(60 * 30_000_001, "0123456789abcdef")
    assert release.current()[0] < first < later < 2**32
    assert name == f"{release.current()[1]}-test.01234567"


def the_list_is_uploaded_last(folder: Path) -> None:
    files = [folder / name for name in (LIST_FILE, "CLOCK.ELF", "EvolOS-1.zip", KERNEL)]
    assert [file.name for file in test_channel.in_order(files)] == ["CLOCK.ELF", KERNEL, LIST_FILE]


def everything_from_others_has_its_license_text(folder: Path) -> None:
    found = licenses.packages()
    # One from each program: cells, kernel, firmware, player, page and the standard library.
    names = {one.name for one in found}
    assert {"smoltcp", "uefi", "esp-hal", "symphonia", "blitz-dom", "stylo", "boa_engine", "std"} <= names, names
    assert not {name for name in names if name.startswith("evolos-")}, "our own is under our license"
    assert not [one for one in found if ".git/" in one.source], "nobody can open such an address"
    stylo = next(one for one in found if one.name == "stylo")
    assert "Mozilla Public License" in stylo.texts()[0], "it has only the text of somebody else in a folder below"
    own = licenses.read(ROOT / "LICENSE")
    assert not [one.name for one in found if own in one.texts()], "our license is not the one of others"
    assert licenses.place(folder) == [licenses.FILE]
    text = (folder / licenses.FILE).read_text(encoding="utf-8")
    words = " ".join(text.split())
    for one in found:
        assert f"\n{one.name} {one.version}, {one.license}, https://" in text, one
        # The same text with other line breaks is in the file only once.
        assert all(" ".join(part.split()) in words for part in one.texts()), one
    for name in (
        "LICENSE", "LICENSES/MPL-2.0.txt", "vendor/nightrun/LICENSE", "elements/assets/OFL.txt",
        "boot/assets/SPLEEN-LICENSE", "drivers/net/igc/LICENSE-INTEL", "drivers/net/iwx/LICENSE-OPENBSD",
    ):
        assert licenses.read(ROOT / name) in text, name


def a_missing_license_text_ends_the_build(folder: Path) -> None:
    def texts(license: str, name: str = "strange", is_part: bool = False) -> list[str]:
        return licenses.Package(name, "1.0.0", license, "https://example.org", package, is_part).texts()

    package = folder / "project" / "strange"
    package.mkdir(parents=True)
    for license in ("MIT", "MIT AND Apache-2.0", "(MIT OR Apache-2.0) AND IJG", ""):
        assert "without its license text" in ends(texts, license), license
    for license in ("MIT OR Apache-2.0", "Apache-2.0/MIT"):
        assert "Apache License" in texts(license)[0], license
    assert "Visly" in texts("MIT", "taffy")[0]
    (package / "vendored").mkdir()
    (package / "vendored" / "LICENSE").write_text("of a part", encoding="utf-8")
    assert "without its license text" in ends(texts, "MIT"), "the text of a part is not the one of the package"
    assert ["Apache License" in text for text in texts("Apache-2.0")] == [True, False]
    (package.parent / "Cargo.lock").touch()
    (package.parent / "LICENSE-MIT").write_text("of the project", encoding="utf-8")
    assert texts("MIT", is_part=True) == ["of the project", "of a part"]
    assert "without its license text" in ends(texts, "MIT"), "what lies around a package is not its own"
    (package / "COPYING").write_text("its own", encoding="utf-8")
    assert texts("MIT", is_part=True) == ["its own", "of a part"]


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        a_release_has_all_files(Path(tmp))
        a_key_that_evolos_does_not_know_is_refused(Path(tmp))
        a_version_fits_into_its_place(Path(tmp))
        a_test_pc_trusts_one_more_key(Path(tmp))
        the_list_is_uploaded_last(Path(tmp))
        a_missing_license_text_ends_the_build(Path(tmp))
        everything_from_others_has_its_license_text(Path(tmp))
    test_versions_only_grow()
    nothing_begins_with_test_keys_or_changes()
    print("OK: a version is signed, and nobody else can do it. All license texts are there.")
