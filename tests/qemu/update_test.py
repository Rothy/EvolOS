"""Updates EvolOS in QEMU from a virtual USB stick and loads drivers, also with
everything that can go wrong."""

import shutil
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tests")]

import drivers  # noqa: E402
import fake_driver  # noqa: E402
import fake_serial_driver  # noqa: E402
import versions_on_stick as versions  # noqa: E402
from boot_test import FAILED, Person, Picture, agree_to_install  # noqa: E402
from build import CELL_TARGET, build_system, compile_package  # noqa: E402
from drivers_test import make_driver  # noqa: E402
from fake_network import FakeNetwork  # noqa: E402
from fat32 import write_image  # noqa: E402
from large_disks import LargeDisks  # noqa: E402
from qemu import Guest  # noqa: E402
from release import PURPOSE, sign  # noqa: E402
from test_channel import CHANNEL  # noqa: E402
from versions import LIST_FILE, TEST_CHANNEL, current, write_list  # noqa: E402

BOOT_TIMEOUT = 300
# A new version has to run without a crash for half a minute.
TRIAL_TIMEOUT = 120
NUMBER, OLD = current()
NEW, NEWEST = "9.0.0", "9.1.0"
COPIED = "good copied\n"
RELEASES = "/Rothy/EvolOS/releases"
NEWEST_LIST = f"{RELEASES}/latest/download/{LIST_FILE}"
DRIVERS = f"{RELEASES}/download/{drivers.TAG}"
DRIVER_LIST = f"{DRIVERS}/{drivers.LIST_FILE}"
READER_RUNS = "[driver 1] The slot is empty."
PORT_RUNS = "[driver 1] The port hears itself."
NEWEST_READER = "The slot is empty, says version 3."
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
            if guest.is_running():
                guest.screenshot(FAILED)
            raise
        finally:
            guest.stop()

    def make_room(self) -> None:
        """The first start does it."""
        self.start(lambda guest: guest.expect("start chat", BOOT_TIMEOUT))
        assert versions.read_from(self.image, versions.FOLDER, "B.EVO")

    def put(self, change: Callable[[dict[str, bytes]], None] = lambda _: None) -> None:
        """A new version waits in the first place for its trial."""
        text, files = versions.version(self.files, NUMBER + 1, NEW)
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
        self.wait_for_chat()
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

    def open_hardware(self) -> None:
        """With the focus on the first button of the device without a driver."""
        self.ask("show hardware")
        self.wait("EvolOS Setup", Picture.shows_setup)
        self.look()
        self.press("right")

    def press_for(self, *keys: str, text: str) -> None:
        """The last key may leave the screen as it was, so only the log counts for it."""
        log = len(self.guest.output)
        for key in keys[:-1]:
            self.press(key)
        self.guest.key(keys[-1])
        self.guest.expect(text, REPLY_TIMEOUT, log)
        self.look()

    def expect(self, state: str, log: int = 0) -> None:
        self.guest.expect(f"[updates] {state}", LOAD_TIMEOUT, log)


def online(
    stick: Stick, scene: Callable[[Guest, Owner, FakeNetwork], None], more: tuple[str, ...] = ()
) -> None:
    network = FakeNetwork(more=more)
    try:
        stick.start(
            lambda guest: scene(guest, Owner(guest, stick.folder), network), network.devices()
        )
    finally:
        network.stop()


def publish(
    network: FakeNetwork, stick: Stick, changes: dict[str, bytes], number: int = NUMBER + 1, name: str = NEW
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


def signed(
    stick: Stick, text: str, key_name: str = "test-update-key", purpose: str = PURPOSE
) -> bytes:
    key = versions.make_key(key_name)
    file = stick.folder / LIST_FILE
    file.write_text(text, encoding="utf-8", newline="\n")
    return sign(file, key, key.with_suffix(".pub").read_text(encoding="utf-8"), purpose)


def listed_reader(
    stick: Stick, number: int, version: int = 1, program: str = fake_driver.PROGRAM
) -> tuple[str, dict[str, bytes]]:
    """The text of a list with the driver of a card reader, and its program."""
    folder = stick.folder / f"drivers-{number}"
    make_driver(folder, "card-reader", "4433", more=f"version = {version}\n", program=program)
    found = drivers.drivers_in(folder)
    files = {f"{DRIVERS}/{driver.file}": driver.program for driver in found}
    return drivers.list_text(found, number), files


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
        publish(network, stick, new, number=NUMBER)
        owner.begin(network)
        owner.choose(BUTTON, "Newest")

        publish(network, stick, new)
        files = network.github.files
        good = files[NEWEST_LIST]
        text = good.decode().split("-----BEGIN")[0]
        by_a_stranger = signed(stick, text, "test-strange-key")
        higher = good.replace(b"number %d" % (NUMBER + 1), b"number %d" % (NUMBER + 2))
        assert higher != good
        for false in (by_a_stranger, higher):
            files[NEWEST_LIST] = false
            owner.choose(BUTTON, "Failed(Signature)")

        files[NEWEST_LIST] = good
        clock = f"{RELEASES}/download/v{NEW}/CLOCK.ELF"
        files[clock] = files[clock][:-1] + b"!"
        owner.choose(BUTTON, "Available")
        owner.choose(BUTTON, "Failed(WrongFile)")

    online(stick, scene)
    stick.start(stick.expect_old)


def a_test_pc_follows_its_channel(stick: Stick) -> None:
    """It takes the newest test version, also if a higher one for people is there."""
    built = compile_package(
        "evolos-updates", CELL_TARGET, ROOT / "target" / "test-channel", for_test={TEST_CHANNEL: CHANNEL}
    )
    files = stick.folder / "channel"
    shutil.copytree(stick.files.parent, files)
    shutil.copyfile(built / "updates", files / "EVOLOS" / "UPDATES.ELF")
    write_list(files / "EVOLOS", versions.names_in(files / "EVOLOS"))
    test_pc = Stick(files, stick.folder)
    name = f"{OLD}-test.0123abcd"

    def scene(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        publish(network, test_pc, same_but_new(test_pc, "CLOCK.ELF"), NUMBER + 5, NEWEST)
        for_people = network.github.files
        publish(network, test_pc, same_but_new(test_pc, "CLOCK.ELF"), NUMBER + 1, name)
        channel = {
            f"{RELEASES}/download/{CHANNEL}/{path.rsplit('/', 1)[1]}": data
            for path, data in network.github.files.items()
        }
        network.github.files = for_people | channel
        owner.begin(network)
        owner.choose(BUTTON, "Available")
        log = len(guest.output)
        owner.choose(BUTTON, "TakesOver")
        guest.expect(f"version {name} takes over", REPLY_TIMEOUT, log)
        guest.expect("this version works and stays", TRIAL_TIMEOUT, log)
        paths = {request.split()[1].decode() for request in network.github.requests}
        assert paths == {f"{RELEASES}/download/{CHANNEL}/{file}" for file in (LIST_FILE, "CLOCK.ELF")}

    online(test_pc, scene)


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
        publish(network, stick, same_but_new(stick, "CLOCK.ELF"), NUMBER + 2, NEWEST)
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


def a_listed_driver_stays(stick: Stick) -> None:
    text, files = listed_reader(stick, 3)

    def load(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        network.github.files = {"/nothing": b"nobody published drivers yet"}
        owner.begin(network)
        guest.key("esc")
        owner.open_hardware()
        assert not network.github.names, "nobody asked for it"
        owner.press_for("ret", text="the list of drivers has number 0")
        network.github.files = files | {DRIVER_LIST: signed(stick, text, purpose=drivers.PURPOSE)}
        owner.press_for("ret", text="the list has the driver card-reader 1")
        owner.press("ret")
        question = owner.look()
        owner.press("ret")  # Enter alone says no.
        owner.wait("the page", lambda now: now != question)
        owner.look()
        assert loaded(network) == {drivers.LIST_FILE}, "nobody agreed yet"
        owner.press("ret")  # The focus is on the same button again.
        owner.wait("the question", lambda now: now == question)
        log = len(guest.output)
        owner.press("right")
        owner.press("ret")
        guest.expect("a driver from the list is loaded", REPLY_TIMEOUT, log)
        guest.expect(READER_RUNS, REPLY_TIMEOUT, log)
        guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)
        owner.look()

    online(stick, load, fake_driver.DEVICE)

    def offline(guest: Guest) -> None:
        owner = Owner(guest, stick.folder)
        guest.expect(READER_RUNS, BOOT_TIMEOUT)
        owner.wait_for_chat()
        owner.open_hardware()
        owner.press("tab")  # Remove
        owner.press("ret")
        owner.look()
        owner.press_for("right", "ret", text="[storage] saved a view")

    stick.start(offline, fake_driver.DEVICE)

    def without(guest: Guest) -> None:
        guest.expect("[storage] found 0 views", BOOT_TIMEOUT)
        guest.expect("start chat", BOOT_TIMEOUT)
        assert "[driver 1]" not in guest.output

    stick.start(without, fake_driver.DEVICE)


def a_listed_driver_reaches_into_the_pc(stick: Stick) -> None:
    it = fake_serial_driver
    vendor, product = it.IDS.split(":")
    folder = stick.folder / "drivers"
    make_driver(folder, "serial-port", product, program=it.PROGRAM, bus="pci", vendor=vendor)
    found = drivers.drivers_in(folder, "pci")
    text = drivers.list_text(found, 3)
    files = {f"{DRIVERS}/{driver.file}": driver.program for driver in found}

    def load(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        network.github.files = files | {DRIVER_LIST: signed(stick, text, purpose=drivers.PURPOSE)}
        owner.begin(network)
        guest.key("esc")
        owner.open_hardware()
        owner.press_for("ret", text="the list has the driver serial-port 1")
        owner.press("ret")
        owner.look()
        assert loaded(network) == {drivers.LIST_FILE}, "nobody agreed yet"
        log = len(guest.output)
        owner.press("right")
        owner.press("ret")
        guest.expect(PORT_RUNS, REPLY_TIMEOUT, log)
        guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)
        owner.look()

    online(stick, load, it.DEVICE)
    stick.start(lambda guest: guest.expect(PORT_RUNS, BOOT_TIMEOUT), it.DEVICE)


def a_newer_driver_replaces_the_old_one(stick: Stick) -> None:
    # EvolOS has no driver for sound, so the person looks for one and gets the whole list.
    devices = (*fake_driver.DEVICE, "-audiodev", "none,id=none", "-device", "usb-audio,audiodev=none")
    newest = fake_driver.PROGRAM.replace("The slot is empty.", NEWEST_READER)

    def put_list(network: FakeNetwork, number: int, version: int, program: str) -> None:
        text, files = listed_reader(stick, number, version, program)
        network.github.files = files | {DRIVER_LIST: signed(stick, text, purpose=drivers.PURPOSE)}

    def look_again(owner: Owner, version: int, buttons: int) -> None:
        """The reader has this many buttons, and the next one looks for a driver."""
        owner.press("esc")
        owner.open_hardware()
        for _ in range(buttons):
            owner.press("tab")
        owner.press_for("ret", text=f"the list has the driver card-reader {version}")
        for _ in range(3):
            owner.press("shift-tab")
        owner.look()

    def load(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        put_list(network, 3, 1, fake_driver.PROGRAM)
        owner.begin(network)
        guest.key("esc")
        owner.open_hardware()
        owner.press_for("ret", text="the list has the driver card-reader 1")
        owner.press_for("ret", "right", "ret", text=READER_RUNS)

        put_list(network, 4, 2, fake_driver.BROKEN)
        look_again(owner, 2, buttons=2)
        network.github.requests.clear()
        log = len(guest.output)
        owner.press("ret")
        question = owner.look()
        owner.press("ret")  # Enter alone says no.
        owner.wait("the page", lambda now: now != question)
        owner.look()
        assert not network.github.requests, "nobody agreed yet"
        # The focus is on the same button again.
        owner.press_for("ret", "right", "ret", text="a driver from the list is loaded")
        log = guest.expect("The reader refuses the question.", REPLY_TIMEOUT, log)
        guest.expect(READER_RUNS, REPLY_TIMEOUT, log)
        owner.look()
        assert "[storage] saved a view" not in guest.output[log:], "the old one stays"

        put_list(network, 5, 3, newest)
        look_again(owner, 3, buttons=3)
        log = len(guest.output)
        owner.press_for("ret", "right", "ret", text=NEWEST_READER)
        assert "[storage] saved a view" not in guest.output[log:], "it has to prove itself first"
        guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)
        owner.look()

    online(stick, load, devices)

    def offline(guest: Guest) -> None:
        guest.expect(NEWEST_READER, BOOT_TIMEOUT)

    stick.start(offline, devices)


def no_false_driver_gets_in(stick: Stick) -> None:
    text, files = listed_reader(stick, 3)
    good = signed(stick, text, purpose=drivers.PURPOSE)

    def false(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        owner.begin(network)
        guest.key("esc")
        owner.open_hardware()
        by_a_stranger = signed(stick, text, "test-strange-key", drivers.PURPOSE)
        for_versions = signed(stick, text)
        for list_file in (by_a_stranger, for_versions, good.replace(b"number 3", b"number 4")):
            network.github.files = files | {DRIVER_LIST: list_file}
            owner.press_for("ret", text="no driver from the list: Signature")

        changed = {path: b"!" + program[1:] for path, program in files.items()}
        network.github.files = changed | {DRIVER_LIST: good}
        owner.press_for("ret", text="the list of drivers has number 3")
        owner.press_for("ret", "right", "ret", text="no driver from the list: WrongFile")
        guest.expect("[storage] saved", REPLY_TIMEOUT)
        assert "[driver 1]" not in guest.output

    online(stick, false, fake_driver.DEVICE)

    def older(guest: Guest, owner: Owner, network: FakeNetwork) -> None:
        text, files = listed_reader(stick, 2)
        network.github.files = files | {DRIVER_LIST: signed(stick, text, purpose=drivers.PURPOSE)}
        guest.expect("[network] Online", BOOT_TIMEOUT)
        guest.expect("[storage] saved the hardware report", BOOT_TIMEOUT)
        owner.wait_for_chat()
        owner.open_hardware()
        owner.press_for("ret", text="no driver from the list: Older")
        assert "[driver 1]" not in guest.output

    online(stick, older, fake_driver.DEVICE)


SCENES: list[tuple[str, Callable[[Stick], None]]] = [
    ("a new version stays once it runs", a_new_version_stays),
    ("a power cut ends a trial, and the old version starts", a_power_cut_ends_a_trial),
    ("a version with a broken cell goes back to the old one", a_broken_version_goes_back),
    ("a version with a changed file never starts", a_changed_file_never_starts),
    ("an update by hand goes on after a power cut, and starts with the PC", an_update_by_hand),
    ("an update without a restart", an_update_without_a_restart),
    ("a broken update goes back without a restart", a_broken_update_goes_back),
    ("no false list and no false file gets in", nothing_false_gets_in),
    ("a test PC follows its own channel, and nothing else", a_test_pc_follows_its_channel),
    ("off asks nobody", off_asks_nobody),
    ("a driver from the signed list starts at once, stays and can be removed", a_listed_driver_stays),
    ("a driver from the signed list starts for a device inside the PC", a_listed_driver_reaches_into_the_pc),
    ("a newer driver replaces the old one only if it keeps running", a_newer_driver_replaces_the_old_one),
    ("no changed driver, no false list and no older list of drivers gets in", no_false_driver_gets_in),
    ("an installed EvolOS starts the right version and updates itself", an_installed_evolos_updates_itself),
]


def run(*parts: str) -> None:
    """Plays all scenes, or those with one of these parts in their name."""
    scenes = [scene for scene in SCENES if not parts or any(part in scene[0] for part in parts)]
    if not scenes:
        sys.exit("No scene has such a name.")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        files = Path(tmp) / "stick"
        build_system(files, None, versions.for_test(), has_embedded=False)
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
