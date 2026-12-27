"""Updates EvolOS in QEMU from a virtual USB stick, also with everything that can
go wrong."""

import shutil
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

import versions_on_stick as versions  # noqa: E402
from build import build_system  # noqa: E402
from fat32 import write_image  # noqa: E402
from qemu import Guest  # noqa: E402

BOOT_TIMEOUT = 300
# A new version has to run without a crash for half a minute.
TRIAL_TIMEOUT = 120
OLD, NEW = "0.2.0", "0.3.0"
COPIED = "good copied\n"


class Stick:
    """A stick with the version that was just built."""

    def __init__(self, files: Path, folder: Path):
        self.files, self.folder = files / "EVOLOS", folder
        self.image = folder / "stick.img"
        write_image(files, self.image)

    def start(self, scene: Callable[[Guest], None], devices: tuple[str, ...] = ()) -> None:
        guest = Guest(self.image, self.folder, devices=devices, keeps=True)
        try:
            scene(guest)
        except Exception:
            print(guest.output[-6000:])
            raise
        finally:
            guest.stop()

    def make_room(self) -> None:
        """The first start does it."""
        self.start(lambda guest: guest.expect("start chat", BOOT_TIMEOUT))
        assert versions.read_from(self.image, versions.FOLDER, "B.EVO")

    def put(self, change: Callable[[dict[str, bytes]], None] = lambda _: None) -> None:
        """A new version waits in the first place for its trial."""
        text, files = versions.version(self.files, 2, NEW)
        change(files)
        versions.write_into(self.image, "A.EVO", versions.whole(text, files))
        versions.choose(self.image, f"{COPIED}trial a\n")

    def expect_old(self, guest: Guest) -> None:
        guest.expect(f"EvolOS {OLD}", BOOT_TIMEOUT)
        guest.expect("start chat", BOOT_TIMEOUT)
        assert "on trial" not in guest.output


def expect_restart(guest: Guest) -> None:
    guest.expect("the one before it starts again", TRIAL_TIMEOUT)
    guest.wait_for_end("guest-reset", TRIAL_TIMEOUT)


def a_new_version_stays(stick: Stick) -> None:
    stick.make_room()
    stick.put()

    def trial(guest: Guest) -> None:
        guest.expect(f"EvolOS {NEW}", BOOT_TIMEOUT)
        guest.expect("this version is on trial", BOOT_TIMEOUT)
        assert versions.chosen(stick.image) == f"{COPIED}begun a\n"
        guest.expect("this version works and stays", TRIAL_TIMEOUT)

    stick.start(trial)
    assert versions.chosen(stick.image) == "good a\n"

    def again(guest: Guest) -> None:
        guest.expect(f"EvolOS {NEW}", BOOT_TIMEOUT)
        guest.expect("start chat", BOOT_TIMEOUT)
        assert "on trial" not in guest.output

    stick.start(again)


def a_power_cut_ends_a_trial(stick: Stick) -> None:
    stick.make_room()
    stick.put()
    stick.start(lambda guest: guest.expect("this version is on trial", BOOT_TIMEOUT))

    def after(guest: Guest) -> None:
        stick.expect_old(guest)
        guest.expect(f"version {NEW} did not work", BOOT_TIMEOUT)

    stick.start(after)


def a_broken_version_goes_back(stick: Stick) -> None:
    """The list fits, so only the trial shows that a cell does not work."""
    stick.make_room()
    clock = stick.files / "CLOCK.ELF"
    good = clock.read_bytes()
    clock.write_bytes(good[:4096])
    stick.put()
    clock.write_bytes(good)
    stick.start(expect_restart)
    stick.start(stick.expect_old)


def a_changed_file_never_starts(stick: Stick) -> None:
    stick.make_room()

    def change(files: dict[str, bytes]) -> None:
        kernel, cell = files[versions.KERNEL], files["CLOCK.ELF"]
        files["CLOCK.ELF"] = cell[:-1] + bytes([cell[-1] ^ 1])
        assert kernel == files[versions.KERNEL]

    stick.put(change)

    def same_start(guest: Guest) -> None:
        guest.expect("this version is broken", BOOT_TIMEOUT)
        stick.expect_old(guest)
        guest.expect(f"version {NEW} did not work", BOOT_TIMEOUT)

    stick.start(same_start)


SCENES: list[tuple[str, Callable[[Stick], None]]] = [
    ("a new version stays once it runs", a_new_version_stays),
    ("a power cut ends a trial, and the old version starts", a_power_cut_ends_a_trial),
    ("a version with a broken cell goes back to the old one", a_broken_version_goes_back),
    ("a version with a changed file never starts", a_changed_file_never_starts),
]


def run(*parts: str) -> None:
    """Plays all scenes, or those with one of these parts in their name."""
    scenes = [scene for scene in SCENES if not parts or any(part in scene[0] for part in parts)]
    if not scenes:
        sys.exit("No scene has such a name.")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        files = Path(tmp) / "stick"
        build_system(files, None, versions.for_test())
        for name, scene in scenes:
            folder = Path(tmp) / "scene"
            shutil.rmtree(folder, ignore_errors=True)
            folder.mkdir()
            try:
                scene(Stick(files, folder))
            except Exception as error:
                sys.exit(f"ERROR: {name}: {error!r}")
            print(f"OK: {name}.", flush=True)


if __name__ == "__main__":
    run(*sys.argv[1:])
