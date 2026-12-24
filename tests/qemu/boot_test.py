"""Boots EvolOS in QEMU from a virtual USB stick and uses it like a person:
with a keyboard, a mouse and a look at the screen."""

import shutil
import struct
import sys
import tempfile
import time
import zlib
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

from build import CELLS as ALL_CELLS  # noqa: E402
from build import build_system  # noqa: E402
from chain_model import write_gguf  # noqa: E402
from fake_disks import SECRET, FakeDisks  # noqa: E402
from fake_models import ADDRESS as SERVER  # noqa: E402
from fake_models import ModelServer  # noqa: E402
from fake_network import ANSWER, ROUTER, FakeNetwork  # noqa: E402
from fat32 import write_image  # noqa: E402
from model import convert  # noqa: E402
from qemu import Guest, key_name  # noqa: E402

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# Seconds without a change. Two pictures can be the same while a new one is drawn.
REST = 0.5
FAILED = ROOT / "target" / "boot-test-failed.png"

HEADER = 56
COLUMN = 760
COMPOSER = 86
QUESTION = (440, 190)
ADDRESS_QUESTION = (440, 216)
# Colors in elements/src/style.rs.
TEXT = b"\xe9\xf1\xec"
AMBER = b"\xf2\xc1\x4e"
PINK = b"\xf2\x87\x9b"
RAISED = b"\x18\x30\x2d"

# In sdk/saved.
SAVED = b"EvolOS saved 1\n"
SAVED_BYTES = 1 << 20
CHOICE = "model chosen-1.5\nstorage.file.1 chosen-1.5 {size} {memory}\n"
CHOSEN = "chosen.gguf"
REPORT = b"EvolOS hardware report 1\n"
REPORT_BYTES = 32 << 10

LIST = ["- one", "\n- two", "\n- three"]
REMOTE_LIST = ["- near", "\n- far"]
SHUT_DOWN = ['{"name": "shut_down"}']
ENDLESS = ["Again", " and again,", " and on,"]

# In the order of the panel. The manager does not show itself.
CELLS = [name for name in ALL_CELLS if name != "manager"]
# The driver of each network card that QEMU can emulate.
DRIVERS = {"virtio-net-pci": "virtnet", "e1000e": "e1000e"}


class Picture:
    def __init__(self, path: Path):
        kind, size, _, self.pixels = path.read_bytes().split(b"\n", 3)
        assert kind == b"P6"
        self.width, self.height = map(int, size.split())
        self.left = (self.width - COLUMN) // 2

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Picture) and self.pixels == other.pixels

    def lines(self, color: bytes, top: int, bottom: int) -> int:
        """Counts lines of text in the left third of the column."""
        count, inside = 0, False
        for y in range(top, bottom):
            start = (y * self.width + self.left) * 3
            row = self.pixels[start : start + COLUMN]
            found = any(row[x : x + 3] == color for x in range(0, len(row) - 2, 3))
            count += found and not inside
            inside = found
        return count

    def color(self, x: int, y: int) -> bytes:
        start = (y * self.width + x) * 3
        return self.pixels[start : start + 3]

    def shows_question(self, size: tuple[int, int] = QUESTION) -> bool:
        """Looks for the button that agrees."""
        left = (self.width - size[0]) // 2
        bottom = (self.height + size[1]) // 2
        return self.color(left + 30, bottom - 42) == PINK

    def header(self) -> bytes:
        return self.pixels[: HEADER * self.width * 3]

    def body(self) -> bytes:
        return self.pixels[HEADER * self.width * 3 :]

    def shows_panel(self) -> bool:
        return self.color(self.width - 3, self.height - 3) == RAISED

    def answer_lines(self) -> int:
        return self.lines(TEXT, HEADER, self.height - COMPOSER)

    def notices(self) -> int:
        return self.lines(AMBER, HEADER, self.height - COMPOSER)

    def has_warning(self) -> bool:
        return self.lines(AMBER, self.height - COMPOSER, self.height) > 0


class Person:
    def __init__(self, guest: Guest, folder: Path):
        self.guest = guest
        self.shot = folder / "screen.ppm"

    def look(self) -> Picture:
        """Waits until nothing moves."""
        before, since = self.glance(), time.monotonic()
        deadline = since + REPLY_TIMEOUT
        while time.monotonic() < deadline:
            now = self.glance()
            if now != before:
                before, since = now, time.monotonic()
            elif time.monotonic() - since >= REST:
                return now
        raise AssertionError("The screen never rests")

    def glance(self) -> Picture:
        self.guest.screenshot(self.shot)
        return Picture(self.shot)

    def wait(self, what: str, condition: Callable[[Picture], bool]) -> Picture:
        deadline = time.monotonic() + REPLY_TIMEOUT
        while time.monotonic() < deadline:
            if condition(picture := self.glance()):
                return picture
        raise AssertionError(f"Not seen on the screen: {what}")

    def press(self, key: str) -> None:
        """Waits for a reaction, because a slow guest loses keys that come too fast."""
        before = self.glance()
        self.guest.key(key)
        self.wait(f"a reaction to {key}", lambda now: now != before)

    def type(self, text: str) -> None:
        for letter in text:
            self.press(key_name(letter))

    def check_typing(self) -> None:
        empty = self.look()
        self.press("x")
        self.guest.key("backspace")
        self.wait("the empty field", lambda now: now == empty)

    def ask(self, text: str) -> None:
        self.type(f"{text}\n")

    def switch_keyboard(self) -> None:
        us = self.look()
        self.type("switch keyboard to german\n")
        german = self.wait("the German layout", lambda now: now.header() != us.header())
        assert german.body() == us.body()
        self.type("switch keyboard to us\n")
        self.wait("the US layout", lambda now: now == us)

    def shut_down(self) -> None:
        self.type("shut down\n")
        self.wait("the question", Picture.shows_question)
        self.press("right")
        self.guest.key("ret")
        self.guest.expect_power_off(REPLY_TIMEOUT)

    def open_cells(self) -> None:
        """Chooses the chat, whose last button crashes it."""
        self.type("show cells\n")
        self.wait("the cells", Picture.shows_panel)
        self.look()

    def choose_cell(self, name: str) -> None:
        """Expects the panel as it opens."""
        way = CELLS.index(name) - CELLS.index("chat")
        for _ in range(abs(way)):
            self.press("tab" if way > 0 else "shift-tab")
        self.press("ret")
        self.look()

    def restart_cell(self, name: str) -> None:
        self.choose_cell(name)
        for _ in range(len(CELLS) - CELLS.index(name)):
            self.press("tab")
        self.guest.key("ret")

    def set_address(self, address: str, agree: bool) -> None:
        self.type(f"set address {address}/24 router {ROUTER}\n")
        self.wait("the address", lambda now: now.shows_question(ADDRESS_QUESTION))
        if agree:
            self.press("right")
        self.press("ret")


def without_model(guest: Guest, person: Person) -> None:
    guest.expect("MODEL.NRM is not on the stick", BOOT_TIMEOUT)
    person.wait("a warning", Picture.has_warning)
    person.check_typing()
    person.switch_keyboard()
    person.shut_down()


def talking(guest: Guest, person: Person) -> None:
    guest.expect("model ready", BOOT_TIMEOUT)
    guest.expect(": keyboard", BOOT_TIMEOUT)
    person.check_typing()
    person.ask("Hello, who are you?")
    person.wait("the answer", lambda now: now.answer_lines() == len(LIST))

    before = person.look()
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("usb")
    guest.expect("start usb", REPLY_TIMEOUT, log)
    guest.expect(": keyboard", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("the chat after a restart of the keyboard driver", lambda now: now == before)

    log = len(guest.output)
    person.open_cells()
    for _ in [*CELLS[CELLS.index("chat") + 1 :], "Restart", "Crash it"]:
        person.press("tab")
    guest.key("ret")
    guest.expect("start chat", REPLY_TIMEOUT, log)
    person.wait("the answer after a crash of the chat", lambda now: now.answer_lines() == len(LIST))
    person.shut_down()


def crash_while_answering(guest: Guest, person: Person) -> None:
    ready = guest.expect("model ready", BOOT_TIMEOUT)
    person.look()
    person.open_cells()
    person.choose_cell("model")
    person.ask("Never stop")
    person.wait("the start of an answer", lambda now: now.answer_lines() > 0)
    for key in ("shift-tab", "shift-tab", "ret"):  # Over "Show hardware" to "Restart".
        guest.key(key)
    guest.expect("start model", REPLY_TIMEOUT, ready)
    ready = guest.expect("model ready", BOOT_TIMEOUT, ready)
    # An answer that never stops would not let the screen rest.
    lines = person.look().answer_lines()
    assert lines > 0
    person.ask("Once more")
    person.wait("another answer", lambda now: now.answer_lines() > lines)


def model_acts(guest: Guest, person: Person) -> None:
    guest.expect("model ready", BOOT_TIMEOUT)
    person.ask("Who are you?")
    person.wait("an answer", lambda now: now.answer_lines() == 1)
    assert not person.look().shows_question()
    person.ask("Turn it off now")
    person.wait("the question", Picture.shows_question)
    person.press("right")
    guest.key("ret")
    guest.expect_power_off(REPLY_TIMEOUT)


def strong_model(guest: Guest, person: Person, network: FakeNetwork) -> None:
    server = network.server
    guest.expect("model ready", BOOT_TIMEOUT)
    guest.expect("[network] Online", BOOT_TIMEOUT)
    before = person.look()
    log = len(guest.output)
    person.ask("find models")
    log = guest.expect(f"found a server at {SERVER}:11434", REPLY_TIMEOUT, log)
    guest.expect("searched the network", REPLY_TIMEOUT, log)
    person.wait("the panel", Picture.shows_panel)
    person.look()
    # From Close over this PC to the first model that was found.
    for key in ("tab", "tab", "ret"):
        person.press(key)
    person.wait("the question", Picture.shows_question)
    assert not server.conversations
    person.press("right")
    person.press("ret")
    person.look()
    person.press("esc")
    person.wait("the name of the model", lambda now: now.header() != before.header())

    person.ask("Hello")
    lines = len(REMOTE_LIST)
    person.wait("the answer of the server", lambda now: now.answer_lines() == lines)
    assert server.conversations[-1][-1] == ("user", "Hello"), server.conversations

    person.look()
    server.breaks_off = True
    person.ask("Once more")
    lines += 1
    person.wait("the start of an answer", lambda now: now.answer_lines() == lines)
    said = [text for role, text in server.conversations[-1] if role != "system"]
    assert said == ["Hello", "".join(REMOTE_LIST), "Once more"], said

    person.look()
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("picker")
    guest.expect("start picker", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("a notice", lambda now: not now.shows_panel() and now.notices() > 0)
    person.look()
    server.breaks_off = False
    person.ask("And now")
    lines += len(REMOTE_LIST)
    person.wait("another answer of the server", lambda now: now.answer_lines() == lines)

    person.look()
    server.is_on = False
    person.ask("Still there")
    lines += len(LIST)
    person.wait("the answer of this PC", lambda now: now.answer_lines() == lines)
    assert len(server.conversations) == 3
    assert {ip for ip, _ in network.targets} == {"255.255.255.255", ROUTER, ANSWER, SERVER}


def into_the_internet(guest: Guest, person: Person, network: FakeNetwork) -> None:
    log = guest.expect("[network] Online", BOOT_TIMEOUT)
    assert network.targets == {("255.255.255.255", 67), (ROUTER, 53), (ANSWER, 443)}
    network.send_garbage()
    guest.do("set_link net off")
    log = guest.expect("[network] NoCable", REPLY_TIMEOUT, log)
    guest.do("set_link net on")
    log = guest.expect("[network] Online", REPLY_TIMEOUT, log)

    person.type("check network\n")
    log = guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
    assert (network.github.names, network.github.requests) == (["github.com"], [])
    person.wait("the panel", Picture.shows_panel)
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_panel())

    network.has_internet = False
    person.type("check network\n")
    log = guest.expect("[network] NoInternet", REPLY_TIMEOUT, log)
    network.has_internet = True
    log = guest.expect("[network] Online", REPLY_TIMEOUT, log)
    person.wait("the panel", Picture.shows_panel)
    guest.key("esc")

    for name in (DRIVERS[network.card], "network"):
        person.wait("the chat", lambda now: not now.shows_panel())
        person.look()
        person.open_cells()
        person.restart_cell(name)
        log = guest.expect(f"start {name}", REPLY_TIMEOUT, log)
        log = guest.expect("[network] Online", REPLY_TIMEOUT, log)
        guest.key("esc")


def own_address(guest: Guest, person: Person, network: FakeNetwork) -> None:
    first, second = "192.168.76.20", "192.168.76.21"
    log = guest.expect("[network] NoAddress", BOOT_TIMEOUT)
    person.look()
    person.set_address(first, agree=False)
    person.set_address(second, agree=True)
    log = guest.expect("[network] Online", REPLY_TIMEOUT, log)
    assert network.senders == {"0.0.0.0", second}, network.senders

    person.look()
    person.open_cells()
    person.restart_cell("network")
    log = guest.expect("start network", REPLY_TIMEOUT, log)
    guest.expect("[network] Online", REPLY_TIMEOUT, log)
    assert network.senders == {"0.0.0.0", second}, network.senders


def read_disks(guest: Guest, person: Person, disks: FakeDisks) -> None:
    for about in disks.about:
        guest.expect(f": {about}\n", BOOT_TIMEOUT)
    stick = person.shot.with_name("stick.img")
    expected = "".join(f"QEMU NVMe Ctrl: {about}\n" for about in sorted(disks.about))
    deadline = time.monotonic() + REPLY_TIMEOUT
    while f"\nDisks\n{expected}" not in (report := read_report(stick)):
        assert time.monotonic() < deadline, report
        time.sleep(0.5)
    assert SECRET not in report, report

    person.look()
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("nvme")
    guest.expect("start nvme", REPLY_TIMEOUT, log)
    for about in disks.about:
        guest.expect(f": {about}\n", REPLY_TIMEOUT, log)

    guest.key("esc")
    person.look()
    person.shut_down()
    guest.expect("[nvme] the power may go", REPLY_TIMEOUT, log)
    assert "is still busy" not in guest.output
    disks.check_unchanged()


def read_report(stick: Path) -> str:
    data = stick.read_bytes()
    return data[find_block(data, REPORT) :][:REPORT_BYTES].decode()


def find_block(data: bytes, start: bytes) -> int:
    return next(at for at in range(0, len(data), 512) if data.startswith(start, at))


def other_files(data: bytes) -> bytes:
    """What EvolOS must never write to."""
    for start, size in ((SAVED, SAVED_BYTES), (REPORT, REPORT_BYTES)):
        at = find_block(data, start)
        data = data[:at] + data[at + size :]
    # At every start, the firmware notes when it wrote the report.
    # The last character of a name is the kind of the entry.
    for name in (b"EVOLOS     0", b"SAVED      0", b"HARDWARETXT "):
        time = data.index(name) + 22
        data = data[:time] + data[time + 4 :]
    return data


# Each of them ends with a power cut.
def set_settings(guest: Guest, person: Person, image: Path) -> None:
    guest.expect("[storage] found 0 settings", BOOT_TIMEOUT)
    us = person.wait("a warning", Picture.has_warning)
    person.type("switch keyboard to german\n")
    person.wait("the German layout", lambda now: now.header() != us.header())
    guest.expect("[storage] saved 1 settings", REPLY_TIMEOUT)
    guest.expect("[storage] saved the hardware report", REPLY_TIMEOUT)
    guest.stop()
    report = read_report(image)
    for words in ("\nModel: QEMU", "\nNo driver yet\n", "USB controller: ", ", driver usb\n"):
        assert words in report, report
    shutil.copyfile(image, image.with_suffix(".old"))


def keep_settings(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("[storage] found 1 settings", BOOT_TIMEOUT)
    switch_to_us(person)
    guest.expect("[storage] saved 1 settings", REPLY_TIMEOUT, log)
    guest.stop()

    new, old = image.read_bytes(), image.with_suffix(".old").read_bytes()
    assert new != old
    assert other_files(new) == other_files(old), "other files are changed"
    start = find_block(new, SAVED)
    end = start + SAVED_BYTES
    with image.open("r+b") as disk:
        # The first record is in the first half, so the third one is there too.
        disk.seek(start + new[start:end].index(b"keyboard us"))
        disk.write(b"KEY")


def survive_faults(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("[storage] found 1 settings", BOOT_TIMEOUT)
    person.wait("a warning", Picture.has_warning)
    guest.pull_stick()
    log = guest.expect(": gone", REPLY_TIMEOUT, log)
    switch_to_us(person)
    guest.plug_stick(image)
    guest.expect("[storage] saved 1 settings", REPLY_TIMEOUT, log)
    guest.stop()
    assert b"keyboard us" in image.read_bytes()


def switch_to_us(person: Person) -> None:
    """Fails if the layout is not German before."""
    german = person.wait("a warning", Picture.has_warning)
    person.type("switch keyboard to us\n")
    person.wait("the US layout", lambda now: now.header() != german.header())


def saved_record(counter: int, settings: str) -> bytes:
    content = settings.encode()
    start = SAVED.ljust(16, b"\0") + bytes(16) + struct.pack("<QI", counter, len(content))
    return start + struct.pack("<I", zlib.crc32(start + content)) + content


def choose_model(folder: Path, model: Path) -> None:
    folder.mkdir()
    shutil.copyfile(model, folder / "MODEL1.GGU")
    choice = CHOICE.format(size=model.stat().st_size, memory=1)
    (folder / "SETTINGS.DAT").write_bytes(saved_record(1, choice).ljust(SAVED_BYTES, b"\0"))


def change_choice(image: Path, counter: int, size: int, memory: int) -> None:
    with image.open("r+b") as disk:
        disk.seek(find_block(image.read_bytes(), SAVED))
        disk.write(saved_record(counter, CHOICE.format(size=size, memory=memory)))


def answer_as(guest: Guest, person: Person, log: int, answer: list[str]) -> None:
    guest.expect("model ready", BOOT_TIMEOUT, log)
    person.ask("Hello")
    person.wait("the answer", lambda now: now.answer_lines() >= len(answer))
    assert person.look().answer_lines() == len(answer)
    guest.stop()


def start_chosen_model(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("load chosen-1.5, ", BOOT_TIMEOUT)
    answer_as(guest, person, log, REMOTE_LIST)
    change_choice(image, counter=1 << 8, size=image.with_name(CHOSEN).stat().st_size, memory=1 << 20)


def without_enough_memory(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("chosen-1.5 cannot run: memory", BOOT_TIMEOUT)
    answer_as(guest, person, log, LIST)
    change_choice(image, counter=1 << 16, size=1, memory=1)


def without_chosen_file(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("chosen-1.5 cannot run: missing", BOOT_TIMEOUT)
    answer_as(guest, person, log, LIST)


# Several parts use the same stick one after another, and it keeps what they write.
SCENES = [
    ("starts, types and shuts down without a model", without_model, None, ()),
    (
        "finds the way into the internet again after every fault",
        into_the_internet,
        None,
        FakeNetwork,
    ),
    (
        "does the same with a network card of Intel",
        into_the_internet,
        None,
        lambda: FakeNetwork("e1000e"),
    ),
    (
        "uses its own address only after a person agrees",
        own_address,
        None,
        lambda: FakeNetwork(assigns=False),
    ),
    (
        "lets a stronger model in the network answer, and answers alone without it",
        strong_model,
        {"answer": LIST},
        lambda: FakeNetwork(server=ModelServer(REMOTE_LIST)),
    ),
    (
        "keeps settings through power cuts, damage and a stick that is pulled out",
        (set_settings, keep_settings, survive_faults),
        None,
        (),
    ),
    (
        "starts with the model a person chose, or says why it cannot",
        (start_chosen_model, without_enough_memory, without_chosen_file),
        {"answer": LIST},
        (),
    ),
    (
        "shows what is on NVMe disks and changes nothing there",
        read_disks,
        None,
        FakeDisks,
    ),
    (
        "answers, and goes on after crashes of the USB driver and the chat",
        talking,
        {"answer": LIST},
        ("-device", "usb-kbd", "-device", "usb-mouse"),
    ),
    (
        "lets the model switch off only if a person asks and agrees",
        model_acts,
        {"answer": SHUT_DOWN},
        (),
    ),
    (
        "goes on after a crash of the model in the middle of an answer",
        crash_while_answering,
        {"answer": ENDLESS, "endless": True, "effort": 1 << 15},
        (),
    ),
]


def play(name: str, scene: Callable, guest: Guest, folder: Path, *more: object) -> None:
    try:
        scene(guest, Person(guest, folder), *more)
    except Exception as error:
        print(guest.output[-6000:])
        if guest.process.poll() is None:
            guest.screenshot(folder / FAILED.name)
            shutil.copyfile(folder / FAILED.name, FAILED)
            print(f"The screen: {FAILED}")
        sys.exit(f"ERROR: {name}: {error!r}")
    finally:
        guest.stop()


def run() -> None:
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        folder = Path(tmp)
        for name, scene, chain, devices in SCENES:
            model = None
            if chain:
                write_gguf(folder / "chain.gguf", **chain)
                model = folder / "chain.nrm"
                convert(folder / "chain.gguf", model)
            build_system(folder / "stick", model)
            saved = folder / "stick" / "EVOLOS" / "SAVED"
            shutil.rmtree(saved, ignore_errors=True)
            if isinstance(scene, tuple) and start_chosen_model in scene:
                write_gguf(folder / "chain.gguf", REMOTE_LIST)
                convert(folder / "chain.gguf", folder / CHOSEN)
                choose_model(saved, folder / CHOSEN)
            image = folder / "stick.img"
            write_image(folder / "stick", image)
            if isinstance(scene, tuple):
                for part in scene:
                    play(name, part, Guest(image, folder, devices=devices, keeps=True), folder, image)
            elif callable(devices):
                around = devices()
                try:
                    guest = Guest(image, folder, devices=around.devices(), keeps=True)
                    play(name, scene, guest, folder, around)
                finally:
                    around.stop()
            else:
                play(name, scene, Guest(image, folder, devices=devices), folder)
            print(f"OK: {name}.", flush=True)


if __name__ == "__main__":
    run()
