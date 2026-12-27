"""Updates EvolOS in QEMU from a virtual USB stick, also with everything that can
go wrong."""

import shutil
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

import versions_on_stick as versions  # noqa: E402
from boot_test import Person, agree_to_install  # noqa: E402
from build import build_system  # noqa: E402
from fake_network import FakeNetwork  # noqa: E402
from fat32 import write_image  # noqa: E402
from large_disks import LargeDisks  # noqa: E402
from qemu import Guest  # noqa: E402
from release import sign  # noqa: E402
from versions import LIST_FILE  # noqa: E402

BOOT_TIMEOUT = 300
# A new version has to run without a crash for half a minute.
TRIAL_TIMEOUT = 120
OLD, NEW, NEWEST = "0.2.0", "0.3.0", "0.4.0"
COPIED = "good copied\n"
RELEASES = "/Rothy/EvolOS/releases"
NEWEST_LIST = f"{RELEASES}/latest/download/{LIST_FILE}"
REPLY_TIMEOUT = 60
LOAD_TIMEOUT = 300
# EvolOS looks by itself a minute after the start.
FIRST_LOOK = 75
# In the order of the section, behind the first Enter.
OFF, MANUAL, AUTOMATIC, BUTTON = range(4)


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


class Owner(Person):
    """Uses the section with the new versions."""

    def begin(self, network: FakeNetwork) -> None:
        self.guest.expect("[network] Online", BOOT_TIMEOUT)
        self.finish_setup()
        network.github.names.clear()
        self.open_updates()

    def open_updates(self) -> None:
        self.look()
        self.ask("updates")
        self.look()

    def choose(self, place: int, state: str = "") -> None:
        """The focus is at the section, and goes back there with the button."""
        log = len(self.guest.output)
        for key in ("ret", *["tab"] * place):
            self.press(key)
        self.guest.key("ret")
        if state:
            self.expect(state, log)
        self.look()

    def expect(self, state: str, log: int = 0) -> None:
        self.guest.expect(f"[updates] {state}", LOAD_TIMEOUT, log)


def online(stick: Stick, scene: Callable[[Guest, Owner, FakeNetwork], None]) -> None:
    network = FakeNetwork()
    try:
        stick.start(
            lambda guest: scene(guest, Owner(guest, stick.folder), network), network.devices()
        )
    finally:
        network.stop()


def publish(
    network: FakeNetwork, stick: Stick, changes: dict[str, bytes], number: int = 2, name: str = NEW
) -> None:
    """Another version on GitHub, with other content in some files."""
    before = {file: (stick.files / file).read_bytes() for file in changes}
    for file, content in changes.items():
        (stick.files / file).write_bytes(content)
    text, files = versions.version(stick.files, number, name)
    for file, content in before.items():
        (stick.files / file).write_bytes(content)
    released = {f"{RELEASES}/download/v{name}/{file}": data for file, data in files.items()}
    network.github.files = released | {NEWEST_LIST: signed(stick, text)}


def signed(stick: Stick, text: str, key_name: str = "test-update-key") -> bytes:
    key = versions.make_key(key_name)
    file = stick.folder / LIST_FILE
    file.write_text(text, encoding="utf-8", newline="\n")
    return sign(file, key, key.with_suffix(".pub").read_text(encoding="utf-8"))


def same_but_new(stick: Stick, *names: str) -> dict[str, bytes]:
    """Works like before, because nothing reads the end of a program."""
    return {name: (stick.files / name).read_bytes() + b"new" for name in names}


def loaded(network: FakeNetwork) -> set[str]:
    paths = {request.split()[1].decode() for request in network.github.requests}
    return {path.rsplit("/", 1)[1] for path in paths}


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


def an_update_by_hand(stick: Stick) -> None:
    changes = same_but_new(stick, "KEYS.ELF")

    def cut(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        publish(network, stick, changes)
        owner.begin(network)
        assert not network.github.names, "nobody asked for it"
        owner.choose(BUTTON, "Available")
        assert loaded(network) == {LIST_FILE}
        for key in ("ret", *["tab"] * BUTTON):
            owner.press(key)
        guest.key("ret")
        deadline = time.monotonic() + REPLY_TIMEOUT
        while "KEYS.ELF" not in loaded(network):
            assert time.monotonic() < deadline, "it never asks for the file"
            time.sleep(0.01)

    online(stick, cut)

    def again(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        stick.expect_old(guest)
        publish(network, stick, changes)
        guest.expect("[network] Online", BOOT_TIMEOUT)
        owner.open_updates()
        owner.choose(BUTTON, "Available")
        owner.choose(BUTTON, "NextStart")
        assert loaded(network) == {LIST_FILE, "KEYS.ELF"}, "only what is new"
        assert "takes over" not in guest.output

    online(stick, again)

    def after(guest: Guest) -> None:
        guest.expect(f"EvolOS {NEW}", BOOT_TIMEOUT)
        guest.expect("this version works and stays", BOOT_TIMEOUT + TRIAL_TIMEOUT)

    stick.start(after)
    assert versions.chosen(stick.image) == "good a\n"


def an_update_without_a_restart(stick: Stick) -> None:
    def scene(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        publish(network, stick, same_but_new(stick, "CHAT.ELF", "CLOCK.ELF"))
        owner.begin(network)
        owner.choose(BUTTON, "Available")
        owner.choose(BUTTON, "TakesOver")
        assert "takes over" not in guest.output, "a person looks at Setup"
        log = len(guest.output)
        guest.key("esc")
        guest.expect(f"version {NEW} takes over", REPLY_TIMEOUT, log)
        for cell in ("chat", "clock"):
            guest.expect(f"start {cell}\n", REPLY_TIMEOUT, log)
        guest.expect("this version works and stays", TRIAL_TIMEOUT, log)
        owner.expect("Newest", log)
        assert "start display" not in guest.output[log:], "only these cells"
        owner.check_typing()
        owner.open_updates()

    online(stick, scene)
    assert versions.chosen(stick.image) == "good a\n"

    def after(guest: Guest) -> None:
        guest.expect(f"EvolOS {NEW}", BOOT_TIMEOUT)
        guest.expect("start chat", BOOT_TIMEOUT)
        assert "on trial" not in guest.output

    stick.start(after)


def a_broken_update_goes_back(stick: Stick) -> None:
    """It comes by itself, because the owner wants it so."""

    def scene(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        publish(network, stick, {"CLOCK.ELF": (stick.files / "CLOCK.ELF").read_bytes()[:4096]})
        owner.begin(network)
        owner.choose(AUTOMATIC)
        guest.key("esc")
        guest.expect(f"version {NEW} takes over", FIRST_LOOK + LOAD_TIMEOUT)
        log = len(guest.output)
        guest.expect("the one before it is back", TRIAL_TIMEOUT, log)
        owner.expect("Failed(DidNotWork", log)
        guest.expect("start clock\n", REPLY_TIMEOUT, guest.output.index("is back"))
        owner.check_typing()
        owner.open_updates()

    online(stick, scene)
    assert versions.chosen(stick.image) == f"{COPIED}begun a\n"

    def after(guest: Guest) -> None:
        stick.expect_old(guest)
        guest.expect(f"version {NEW} did not work", BOOT_TIMEOUT)

    stick.start(after)


def nothing_false_gets_in(stick: Stick) -> None:
    def scene(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        new = same_but_new(stick, "CLOCK.ELF")
        publish(network, stick, new, number=1)
        owner.begin(network)
        owner.choose(BUTTON, "Newest")

        publish(network, stick, new)
        files = network.github.files
        good = files[NEWEST_LIST]
        text = good.decode().split("-----BEGIN")[0]
        by_a_stranger = signed(stick, text, "test-strange-key")
        for false in (by_a_stranger, good.replace(b"number 2", b"number 3")):
            files[NEWEST_LIST] = false
            owner.choose(BUTTON, "Failed(Signature)")

        files[NEWEST_LIST] = good
        clock = f"{RELEASES}/download/v{NEW}/CLOCK.ELF"
        files[clock] = files[clock][:-1] + b"!"
        owner.choose(BUTTON, "Available")
        owner.choose(BUTTON, "Failed(WrongFile)")

    online(stick, scene)
    stick.start(stick.expect_old)


def off_asks_nobody(stick: Stick) -> None:
    def scene(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        publish(network, stick, same_but_new(stick, "CLOCK.ELF"))
        owner.begin(network)
        owner.choose(AUTOMATIC)
        guest.key("esc")
        owner.open_updates()
        owner.choose(OFF)
        time.sleep(FIRST_LOOK)
        assert not network.github.names

    online(stick, scene)


def an_installed_evolos_updates_itself(stick: Stick) -> None:
    """The disk takes over all versions of the stick, and starts the same one."""
    stick.make_room()
    stick.put()
    versions.choose(stick.image, "good a\n")
    network, disks = FakeNetwork(), LargeDisks()
    devices = (*network.devices(), *disks.devices())

    def scene(guest: Guest) -> None:
        owner = Owner(guest, stick.folder)
        guest.expect(f"EvolOS {NEW}", BOOT_TIMEOUT)
        owner.begin(network)
        guest.key("esc")
        log = agree_to_install(guest, owner)
        guest.expect("[install] installation: Ok(())", LOAD_TIMEOUT, log)
        before = versions.read_from(stick.image, versions.FOLDER, "B.EVO")

        guest.cut_power(has_stick=False)
        guest.expect(f"EvolOS {NEW}", BOOT_TIMEOUT)
        publish(network, stick, same_but_new(stick, "CLOCK.ELF"), 3, NEWEST)
        guest.expect("is open for what you save", BOOT_TIMEOUT)
        guest.expect("[network] Online", BOOT_TIMEOUT)
        owner.open_updates()
        owner.choose(BUTTON, "Available")
        log = len(guest.output)
        owner.choose(BUTTON, "TakesOver")
        guest.expect(f"version {NEWEST} takes over", REPLY_TIMEOUT, log)
        guest.expect("this version works and stays", TRIAL_TIMEOUT, log)

        guest.cut_power(has_stick=False)
        guest.expect(f"EvolOS {NEWEST}", BOOT_TIMEOUT)
        guest.expect("start chat", BOOT_TIMEOUT)
        assert "on trial" not in guest.output
        assert versions.read_from(stick.image, versions.FOLDER, "B.EVO") == before

    try:
        stick.start(scene, devices)
    finally:
        network.stop()
        disks.stop()


SCENES: list[tuple[str, Callable[[Stick], None]]] = [
    ("a new version stays once it runs", a_new_version_stays),
    ("a power cut ends a trial, and the old version starts", a_power_cut_ends_a_trial),
    ("a version with a broken cell goes back to the old one", a_broken_version_goes_back),
    ("a version with a changed file never starts", a_changed_file_never_starts),
    ("an update by hand goes on after a power cut, and starts with the PC", an_update_by_hand),
    ("an update without a restart", an_update_without_a_restart),
    ("a broken update goes back without a restart", a_broken_update_goes_back),
    ("no false list and no false file gets in", nothing_false_gets_in),
    ("off asks nobody", off_asks_nobody),
    ("an installed EvolOS starts the right version and updates itself", an_installed_evolos_updates_itself),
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
