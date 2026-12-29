"""Boots EvolOS in QEMU from a virtual USB stick and uses it like a person:
with a keyboard, a mouse and a look at the screen."""

import contextlib
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from collections.abc import Callable, Iterator
from pathlib import Path
from types import ModuleType

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tests" / "fat32")]

import fake_time  # noqa: E402
from build import CELLS as ALL_CELLS  # noqa: E402
from build import build_system, find_cargo, host_target  # noqa: E402
from chain_model import write_gguf  # noqa: E402
from fake_camera import FakeCamera  # noqa: E402
import fake_odd_camera  # noqa: E402
from fake_disks import SECRET, FakeDisks  # noqa: E402
import fake_driver  # noqa: E402
import fake_pci_driver  # noqa: E402
import fake_serial_driver  # noqa: E402
from fake_models import ADDRESS as SERVER  # noqa: E402
from fake_device import ADDRESS as DEVICE  # noqa: E402
from fake_device import ADDRESS_6 as DEVICE_6  # noqa: E402
from fake_device import LIGHT, FakeDevice  # noqa: E402
from fake_device import PORT as DEVICE_PORT  # noqa: E402
from fake_models import ModelServer  # noqa: E402
from fake_network import ANSWER, ROUTER, FakeNetwork  # noqa: E402
from fake_site import FakeSite  # noqa: E402
from fat32 import read_saved, write_image  # noqa: E402
from files_test import Volume  # noqa: E402
from large_disks import LargeDisks  # noqa: E402
from page_script import allow_scripts, find_scripts  # noqa: E402
from qemu import OLD_AMD, Guest, key_name, vt_d  # noqa: E402
from two_lines import TwoLines, in_one_network, in_two_networks  # noqa: E402
from web_page import end_view, find_page, open_page, trust_test_sites  # noqa: E402

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# Seconds without a change. Two pictures can be the same while a new one is drawn.
REST = 0.5
SOLITAIRE = ROOT / "sdk" / "parts" / "examples" / "solitaire.txt"
KEYS = ROOT / "tests" / "keys" / "with-project.kdbx"
OTHER_KEYS = ROOT / "tests" / "keys" / "aes-aes.kdbx"
FAILED = ROOT / "target" / "boot-test-failed.png"

HEADER = 56
COLUMN = 760
COMPOSER = 86
# The line to the model below every view.
STRIP = 56
PANEL = 420
# What the first line of the view below needs.
BIG = 150
# What the clock may use in the corner at the bottom right.
CLOCK = 120
# In the middle of the dialog that asks for them.
DIGITS = (740, 440, 1180, 560)
QUESTION = (440, 190)
ADDRESS_QUESTION = (440, 216)
SHARE_QUESTION = (560, 362)
PARTS_QUESTION = (560, 1040)
DRIVER_QUESTION = (560, 613)
SCREEN = (1920, 1080)
BACK = (230, 28)
EVOLOS = (78, 28)
# Behind the click on EvolOS, next to the chat.
FIRST_VIEW = (187, 166)
# On the table of the card game.
STOCK = (548, 215)
WASTE = (700, 270)
FREE = (1000, 900)
NOT_NOW = (827, 1021)
# The buttons of an element and of a process.
SHOW_PARTS = ((1185, 291), (1185, 605))
CLOUD_QUESTION = (440, 190)
# Colors in elements/src/style.rs.
TEXT = b"\xe9\xf1\xec"
AMBER = b"\xf2\xc1\x4e"
PINK = b"\xf2\x87\x9b"
RAISED = b"\x18\x30\x2d"
LINE = b"\x2c\x4a\x46"

# In sdk/saved.
SAVED = b"EvolOS saved 1\n"
SAVED_BYTES = 1 << 20
CHOICE = "setup finished\nmodel chosen-1.5\nstorage.file.1 chosen-1.5 {size} {memory}\n"
CHOSEN = "chosen.gguf"
# From the page that "install evolos" opens.
TO_THE_SECOND_DISK = ["tab", "tab", "tab", "tab", "ret"]
# From the models that "find models" opens.
TO_THE_OTHER_KEYS = ["ret", "ret"]
WITH_AN_ID = {"/EVOLOS     /SAVED      /SETTINGSDAT", "/EVOLOS     /SAVED      /DEVICES DAT"}
HARDWARE = "/EVOLOS     /SAVED      /HARDWARETXT"
# For the chip of the fake device.
NEW_FIRMWARE = "FAKE.EFW"
# The firmware has a driver for this source and offers its numbers.
FIRMWARE_RANDOM = ("-device", "virtio-rng-pci")
INCLUDED = "the model that came with EvolOS"
# The included model has to fit, or a person cannot choose it.
MEMORY_TO_CHOOSE = 2560
REPORT = b"EvolOS hardware report 1\n"
REPORT_BYTES = 32 << 10

LIST = ["- one", "\n- two", "\n- three"]
REMOTE_LIST = ["- near", "\n- far"]
SHUT_DOWN = ['{"name": "shut_down"}']
VIEW = [
    '{"title":"First words",',
    '"plan":"One word follows another.",',
    '"blocks":["button"],',
    '"values":{"word":"one"},"computed":{},',
    '"content":[{"big":"{word}"},',
    '{"button":"Next","look":"main",',
    '"do":"word = \'two\'"}]}',
]
# The first question only takes the name, the second one the values too.
TASKS = ["Tent", "Boots", "Lamp", "Rope", "Maps", "Soap"]
READY_MADE = [
    '{"view":"checklist","values":{',
    '"title":"Camping","tasks":[',
    *(f'{{"task":"{task}"}},' for task in TASKS[:-1]),
    f'{{"task":"{TASKS[-1]}"}}]',
    "}}",
]
ENDLESS = ["Again", " and again,", " and on,"]

# In the order of the panel. The manager does not show itself.
CELLS = [name for name in ALL_CELLS if name != "manager"]
# These have no program of their own. The cells of views are only there while one is open.
CELLS.insert(CELLS.index("wifi"), "web")
at = CELLS.index("install") + 1
CELLS.insert(at, "trial")
WITH_OWN_DRIVER = [*CELLS[: at + 1], "driver 1", *CELLS[at + 1 :]]
# The driver of each network card that QEMU can emulate.
DRIVERS = {"virtio-net-pci": "virtnet", "e1000e": "e1000e"}


class Picture:
    def __init__(self, path: Path):
        kind, size, _, self.pixels = path.read_bytes().split(b"\n", 3)
        assert kind == b"P6"
        self.width, self.height = map(int, size.split())
        self.left = (self.width - COLUMN) // 2

    def __eq__(self, other: object) -> bool:
        """The clock goes on in a chat where nothing else happens."""
        return isinstance(other, Picture) and self.without_clock() == other.without_clock()

    def without_clock(self) -> bytes:
        if self.shows_panel() or self.shows_setup() or self.shows_column():
            return self.pixels
        row, right = self.width * 3, (self.left + COLUMN) * 3
        top = (self.height - CLOCK) * row
        rows = (self.pixels[start : start + right] for start in range(top, len(self.pixels), row))
        return self.pixels[:top] + b"".join(rows)

    def clock(self) -> bytes:
        return self.part(self.left + COLUMN, self.height - CLOCK, self.width, self.height)

    def shows_clock(self) -> bool:
        return TEXT in self.clock()

    def field(self) -> bytes:
        """What a person writes."""
        bottom = self.height - COMPOSER // 2
        return self.part(self.left, self.height - COMPOSER, self.left + COLUMN, bottom)

    def part(self, left: int, top: int, right: int, bottom: int) -> bytes:
        starts = (y * self.width * 3 for y in range(top, bottom))
        return b"".join(self.pixels[start + left * 3 : start + right * 3] for start in starts)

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
        """Looks for the button that agrees, in the middle of the chat or of a view."""
        left = (self.width - size[0]) // 2
        bottoms = ((height + size[1]) // 2 for height in (self.height, self.height - STRIP))
        return any(self.color(left + 30, bottom - 42) == PINK for bottom in bottoms)

    def header(self) -> bytes:
        return self.pixels[: HEADER * self.width * 3]

    def shows_setup(self) -> bool:
        """The open section is as high as the screen."""
        return self.color(self.width // 2, 3) == RAISED

    def shows_lock(self) -> bool:
        """The question for the passphrase at the start has no header."""
        return TEXT not in self.header() and self.answer_lines() > 0

    def shows_panel(self) -> bool:
        return self.color(self.width - 3, self.height - 3) == RAISED and not self.shows_setup()

    def shows_menu(self) -> bool:
        """The views are on the left, and the cells on the right."""
        return self.color(3, self.height - 3) == RAISED and self.shows_panel()

    def shows_view(self) -> bool:
        """The header is bright, and there is no field for a message."""
        has_field = self.color(self.width // 2, self.height - COMPOSER + 8) == RAISED
        return self.color(3, HEADER - 1) == LINE and not has_field

    def shows_drawn_view(self) -> bool:
        """Its cell needs a moment for the first picture."""
        return self.shows_view() and self.answer_lines() > 0

    def shows_column(self) -> bool:
        """The conversation is beside the view."""
        return self.color(self.width - PANEL, self.height // 2) == LINE

    def big_line(self) -> bytes:
        return self.part(self.left, HEADER, self.left + COLUMN, HEADER + BIG)

    def waste(self) -> bytes:
        """Where a card from the stock arrives."""
        return self.part(650, 120, 790, 310)

    def free(self) -> bytes:
        """Where no card lies."""
        return self.part(850, 780, 1150, 1000)

    def parts(self) -> bytes:
        """The list of what can be shared, without the buttons at its right."""
        return self.part(700, 100, 1130, 700)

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

    def finish_setup(self) -> None:
        """It opens by itself on a new stick, and Enter is enough."""
        self.wait("EvolOS Setup", Picture.shows_setup)
        self.press("ret")
        self.wait("the chat", lambda now: not now.shows_setup())

    def continue_without_keys(self) -> None:
        self.wait("the question for the passphrase", Picture.shows_lock)
        self.press("tab")
        self.guest.key("ret")
        self.wait("what comes afterwards", lambda now: not now.shows_lock())

    def move(self, x: int, y: int) -> None:
        self.guest.point(x / SCREEN[0], y / SCREEN[1])

    def click(self, x: int, y: int) -> None:
        self.move(x, y)
        self.guest.hold(True)
        self.guest.hold(False)

    def close_setup(self) -> None:
        self.wait("EvolOS Setup", Picture.shows_setup)
        self.guest.key("esc")
        self.wait("the chat", lambda now: not now.shows_setup())

    def use_model(self, keys: list[str], name: str) -> None:
        """Presses the keys from the section of the models on."""
        log = len(self.guest.output)
        lines = self.look().answer_lines()
        self.ask("find models")
        self.wait("EvolOS Setup", Picture.shows_setup)
        self.look()
        for key in keys:
            self.press(key)
        self.guest.expect(f"{name} takes over", REPLY_TIMEOUT, log)
        self.guest.expect("model ready", BOOT_TIMEOUT, log)
        self.look()
        self.close_setup()
        assert self.look().answer_lines() == lines, "the conversation stays"

    def type(self, text: str) -> None:
        for letter in text:
            self.press(key_name(letter))

    def clear_hint(self) -> None:
        """A hint, such as the one about a device at USB, goes with the first key."""
        self.look()
        self.press("x")
        self.press("backspace")

    def check_typing(self) -> None:
        self.clear_hint()
        empty = self.look()
        self.press("x")
        self.guest.key("backspace")
        self.wait("the empty field", lambda now: now == empty)

    def ask(self, text: str) -> None:
        self.type(f"{text}\n")

    def write_key(self, key: str) -> bytes:
        """Returns how the letter of this key looks."""
        self.press(key)
        field = self.look().field()
        self.press("backspace")
        return field

    def switch_keyboard(self) -> None:
        """Only Y and Z are swapped."""
        letters = [self.write_key(key) for key in "yzx"]
        assert len(set(letters)) == 3
        self.ask("switch keyboard to german")
        assert [self.write_key(key) for key in "zyx"] == letters
        self.ask("switch keyboard to us")
        assert [self.write_key(key) for key in "yzx"] == letters

    def set_zone(self) -> None:
        utc = self.wait("the clock", Picture.shows_clock)
        self.ask("set time zone to kathmandu")
        self.wait("another time", lambda now: now.shows_clock() and now.clock() != utc.clock())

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

    def choose_cell(self, name: str, cells: list[str] = CELLS) -> None:
        """Expects the panel as it opens."""
        way = cells.index(name) - cells.index("chat")
        for _ in range(abs(way)):
            self.press("tab" if way > 0 else "shift-tab")
        self.press("ret")
        self.look()

    def restart_cell(self, name: str, cells: list[str] = CELLS) -> None:
        self.choose_cell(name, cells)
        for _ in range(len(cells) - cells.index(name)):
            self.press("tab")
        self.guest.key("ret")

    def use_card(self, steps: int) -> None:
        """Presses a button of the last card, counted back from the text field."""
        for _ in range(steps):
            self.press("shift-tab")
        self.press("ret")

    def set_address(self, address: str, agree: bool) -> None:
        self.type(f"set address {address}/24 router {ROUTER}\n")
        self.wait("the address", lambda now: now.shows_question(ADDRESS_QUESTION))
        if agree:
            self.press("right")
        self.press("ret")


def without_model(guest: Guest, person: Person) -> None:
    guest.expect("MODEL.GGU is missing", BOOT_TIMEOUT)
    person.finish_setup()
    person.wait("a warning", Picture.has_warning)
    person.check_typing()
    person.switch_keyboard()
    person.set_zone()
    person.ask("open settings")
    person.close_setup()
    person.shut_down()


def driver_as_program(guest: Guest, person: Person) -> None:
    """The stick has no PS2.ELF, so the program in the same folder has to do."""
    prepared = "[ps2] keyboard true, mouse true"
    guest.expect(prepared, BOOT_TIMEOUT)
    person.finish_setup()
    person.wait("a warning", Picture.has_warning)
    person.check_typing()
    person.switch_keyboard()
    before = person.look()
    guest.do("mouse_move 60 40")
    person.wait("the mouse pointer", lambda now: now != before)

    before = person.look()
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("ps2")
    guest.expect(prepared, REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("the chat after a restart of the driver", lambda now: now == before)
    person.shut_down()


def talking(guest: Guest, person: Person) -> None:
    guest.expect("model ready", BOOT_TIMEOUT)
    guest.expect(": keyboard", BOOT_TIMEOUT)
    # Nobody knows what is behind it, so nothing may open it without a person.
    guest.expect("port 1: waits for a person", BOOT_TIMEOUT)
    person.finish_setup()
    person.check_typing()
    person.ask("Hello, who are you?")
    person.wait("the answer", lambda now: now.answer_lines() == len(LIST))

    before = person.look()
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("usb")
    guest.expect("start usb", REPLY_TIMEOUT, log)
    guest.expect(": keyboard", REPLY_TIMEOUT, log)
    guest.expect("port 1: waits for a person", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.clear_hint()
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
    person.finish_setup()
    person.look()
    person.open_cells()
    person.choose_cell("model")
    person.ask("Never stop")
    person.wait("the start of an answer", lambda now: now.answer_lines() > 0)
    for key in ("shift-tab", "ret"):  # Back to "Restart".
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
    person.finish_setup()
    # This model wants to switch off whatever it hears. Enter alone says no.
    person.ask("Who are you?")
    person.wait("the question", Picture.shows_question)
    person.press("ret")
    person.wait("the chat", lambda now: not now.shows_question())
    person.ask("Turn it off now")
    person.wait("the question again", Picture.shows_question)
    person.press("right")
    guest.key("ret")
    guest.expect_power_off(REPLY_TIMEOUT)


def build_view(person: Person) -> None:
    person.ask("I need a flibber")
    person.wait("that nothing is ready", lambda now: now.answer_lines() > 0)
    assert not person.look().shows_view()
    person.use_card(4)  # "Build it anyway"
    person.wait("the view", Picture.shows_drawn_view)


def make_view(guest: Guest, person: Person) -> None:
    guest.expect("model ready", BOOT_TIMEOUT)
    person.finish_setup()
    build_view(person)
    begin = person.look()
    # The focus is on its only button.
    person.press("ret")
    changed = person.look()
    assert changed.big_line() != begin.big_line()

    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_view())
    person.look()
    person.use_card(3)  # "Open"
    person.wait("the view as it was", lambda now: now.big_line() == changed.big_line())


def keep_view(guest: Guest, person: Person, image: Path) -> None:
    guest.expect("[storage] found 0 views", BOOT_TIMEOUT)
    guest.expect("model ready", BOOT_TIMEOUT)
    person.finish_setup()
    build_view(person)
    guest.expect("[storage] saved a view", REPLY_TIMEOUT)


def find_view(guest: Guest, person: Person, image: Path) -> None:
    guest.expect("[storage] found 1 views", BOOT_TIMEOUT)
    log = guest.expect("model ready", BOOT_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    person.look()
    person.click(*EVOLOS)
    person.wait("the views and the cells", Picture.shows_menu)
    person.look()
    person.click(*FIRST_VIEW)
    person.wait("the view", Picture.shows_drawn_view)
    begin = person.look()
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)

    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_view())
    person.look()
    person.ask("first words")
    person.wait("the same view", lambda now: now.shows_view() and now.big_line() == begin.big_line())

    # The focus is on its only button.
    person.press("ret")
    assert person.look().big_line() != begin.big_line()
    end_view(guest, person)
    person.wait("the view from its beginning", lambda now: now.big_line() == begin.big_line())
    person.press("ret")
    assert person.look().big_line() != begin.big_line()


def share_view(guest: Guest, person: Person, network: FakeNetwork) -> None:
    guest.expect("model ready", BOOT_TIMEOUT)
    guest.expect("[network] Online", BOOT_TIMEOUT)
    person.finish_setup()
    build_view(person)
    network.github.names.clear()
    guest.key("esc")
    person.wait("the question", lambda now: now.shows_question(SHARE_QUESTION))
    assert not network.github.names
    log = len(guest.output)
    person.press("shift-tab")  # Enter alone says no.
    guest.key("ret")
    # Signing in comes first, and this GitHub cannot prove who it is.
    guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
    person.wait("the chat", lambda now: not now.shows_question(SHARE_QUESTION))
    assert (network.github.names, network.github.requests) == (["github.com"], [])

    # EvolOS asks once for each view.
    person.use_card(4)  # "Open"
    person.wait("the view", Picture.shows_drawn_view)
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_view())
    assert not person.look().shows_question(SHARE_QUESTION)


def open_ready_made(guest: Guest, person: Person) -> None:
    guest.expect("model ready", BOOT_TIMEOUT)
    person.finish_setup()
    person.ask("I need a checklist")
    person.wait("the view", Picture.shows_drawn_view)
    assert person.look().answer_lines() >= len(TASKS)


def choose_strong_model(guest: Guest, person: Person, server: ModelServer) -> None:
    guest.expect("model ready", BOOT_TIMEOUT)
    guest.expect("[network] Online", BOOT_TIMEOUT)
    person.finish_setup()
    before = person.look()
    log = len(guest.output)
    person.ask("find models")
    log = guest.expect(f"found a server at {SERVER}:11434", REPLY_TIMEOUT, log)
    guest.expect("searched the network", REPLY_TIMEOUT, log)
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.look()
    # The focus is on the first model that was found.
    person.press("ret")
    person.wait("the question", Picture.shows_question)
    assert not server.conversations
    person.press("right")
    person.press("ret")
    person.look()
    person.close_setup()
    person.wait("the name of the model", lambda now: now.header() != before.header())


def strong_model(guest: Guest, person: Person, network: FakeNetwork) -> None:
    server = network.server
    choose_strong_model(guest, person, server)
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
    assert {ip for ip, _ in network.targets} == {
        "255.255.255.255", ROUTER, ANSWER, SERVER, *fake_time.SERVERS.values()
    }


def ask_in_view(guest: Guest, person: Person, network: FakeNetwork) -> None:
    server = network.server
    choose_strong_model(guest, person, server)
    view = "".join(VIEW)
    press = '{"name": "use_view", "arguments": {"steps": [{"element": "Next"}]}}'
    server.first = [[view], [press], [view.replace("one", "three")]]
    person.ask("I need a flibber")
    person.wait("the view", Picture.shows_drawn_view)
    alone = person.look()

    def ask(text: str) -> str:
        """Writes in the line, and returns what the model got."""
        count = len(server.conversations)
        person.ask(text)
        person.wait("the question", lambda _: len(server.conversations) > count)
        shown = person.look()
        assert shown.shows_view() and shown.shows_column(), "both are visible"
        return server.conversations[-1][-1][1]

    person.press("ctrl-k")
    asked = ask("What comes next")
    assert 'The view "First words" is open.' in asked and 'button "Next"' in asked, asked
    assert "one" in asked and "two" not in asked and "use_view" in asked, asked
    asked = ask("Make the button bigger")
    assert "Make the button bigger" in asked and "word = 'two'" in asked, asked
    asked = ask("Hello")
    assert "three" in asked, asked

    person.press("f11")
    full = person.look()
    assert not full.shows_column() and full.header() != alone.header()
    person.press("esc")
    assert person.look().shows_view()


def play_cards(guest: Guest, person: Person, network: FakeNetwork) -> None:
    server = network.server
    choose_strong_model(guest, person, server)
    cards = SOLITAIRE.read_text(encoding="utf-8")
    broken = cards.replace("function drawCard(", "function takeCard(")
    assert broken != cards
    processes = cards[cards.index("=== processes") :]
    server.first = [in_pieces(broken), in_pieces(processes)]
    person.ask("I need a solitaire")
    person.wait("the table", lambda now: now.color(1000, 900) != now.color(3, 900))
    assert person.look().shows_view()
    (first, second) = server.conversations
    assert first[-1] == ("user", "I need a solitaire")
    assert second[-2][0] == "assistant" and "function takeCard(" in second[-2][1], second[-2]
    assert "`drawCard`" in second[-1][1], second[-1]

    person.move(*FREE)
    empty = person.look()
    person.click(*STOCK)
    person.move(*FREE)
    drawn = person.look()
    assert drawn.waste() != empty.waste()
    person.move(*WASTE)
    guest.hold(True)
    for step in range(1, 11):
        person.move(*(start + (end - start) * step // 10 for start, end in zip(WASTE, FREE)))
    dragged = person.look()
    assert dragged.waste() != drawn.waste() and dragged.free() != drawn.free()
    guest.hold(False)  # No card may lie there.
    person.wait("the card in its old place", lambda now: now.waste() == drawn.waste())

    network.github.names.clear()
    person.click(*BACK)
    person.wait("the parts", lambda now: now.shows_question(PARTS_QUESTION))
    page = person.look()
    for show in SHOW_PARTS:
        person.click(*show)
        assert person.look().parts() != page.parts()
        person.press("ret")  # "Back"
        person.wait("the page as before", lambda now: now.parts() == page.parts())
    person.click(*NOT_NOW)
    person.wait("the chat", lambda now: not now.shows_question(PARTS_QUESTION))
    assert not network.github.names


def shows_camera(red: int, green: int, blue: int) -> Callable[[Picture], bool]:
    """Looks at one place, which has another color in each of the two pictures."""
    expected = (red, green, blue)
    return lambda now: all(abs(a - b) < 12 for a, b in zip(now.color(1350, 312), expected))


DAY, NIGHT = shows_camera(255, 227, 120), shows_camera(33, 33, 69)


def is_off(camera: FakeCamera) -> None:
    deadline = time.monotonic() + REPLY_TIMEOUT
    while camera.is_on:
        assert time.monotonic() < deadline, "the camera stays on"
        time.sleep(0.1)


def see_camera(guest: Guest, person: Person, camera: FakeCamera) -> None:
    """The camera is on only while a person sees its picture."""

    def open_in_chat() -> None:
        person.ask("open the camera")

    def open_in_list() -> None:
        person.ask("show hardware")
        person.wait("EvolOS Setup", Picture.shows_setup)
        person.press("right")
        person.look()
        person.press("ret")

    if camera.is_bulk:
        first, second = shows_camera(0, 0, 255), shows_camera(255, 255, 0)
    else:
        first, second = DAY, NIGHT
    person.finish_setup()
    for count, open_camera in enumerate((open_in_chat, open_in_list), 1):
        assert (camera.starts, camera.is_on) == (count - 1, False), "nobody looks"
        open_camera()
        person.wait("the first picture", lambda now: now.shows_view() and first(now))
        camera.picture = 1
        person.wait("the second picture", second)
        camera.picture = 0
        person.wait("the first picture again", first)
        person.look()
        assert (camera.starts, camera.is_on) == (count, True)
        guest.key("esc")
        person.wait("the chat", lambda now: not now.shows_view() and not first(now))
        is_off(camera)
    person.look()
    person.shut_down()


def build_camera_driver(guest: Guest, person: Person, network: fake_odd_camera.CameraNetwork) -> None:
    """The first program describes the packets wrongly. The log of the try tells the model."""
    server, camera = network.server, network.camera
    choose_strong_model(guest, person, server)
    server.conversations.clear()
    it = fake_odd_camera
    programs = [fake_driver.in_block("This is the driver.", program) for program in (it.BROKEN, it.PROGRAM)]
    versions = [answer for program in programs for answer in (program, it.REVIEW)]
    answers = [it.GUESS, it.FILES, it.DESCRIPTION, it.CHECK, *versions]
    server.first = [in_pieces(answer) for answer in answers]
    log = len(guest.output)

    person.ask("show hardware")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.press("right")
    person.press("tab")
    person.press("ret")  # Build a driver
    log = guest.expect("[workshop] Question\n", REPLY_TIMEOUT, log)
    person.look()
    assert camera.starts == 0, "nobody agreed yet"
    person.press("tab")
    person.press("tab")
    person.press("ret")  # Yes, build the driver
    log = guest.expect("[workshop] Runs\n", REPLY_TIMEOUT, log)
    asked = [conversation[-1][1] for conversation in server.conversations]
    assert len(asked) == 8
    assert "camera.modes(list)" in asked[4]
    assert "no whole picture came" in asked[6] and "a5 00 00 00 ff d8" in asked[6].lower(), asked[6]
    assert (camera.starts, camera.is_on) == (2, False), "on only for the two tries"
    person.look()

    person.press("tab")
    person.press("tab")
    person.press("ret")  # Open camera
    person.wait("the picture", lambda now: now.shows_view() and DAY(now))
    camera.picture = 1
    person.wait("the second picture", NIGHT)
    camera.picture = 0
    person.wait("the picture again", DAY)
    person.look()
    guest.key("esc")
    person.wait("the workshop", lambda now: not DAY(now))
    is_off(camera)
    person.look()
    person.press("tab")  # The focus is still on the button for the camera.
    person.press("ret")  # Yes, it works
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)
    person.wait("the question", lambda now: now.shows_question(DRIVER_QUESTION))
    guest.key("ret")  # Do not share.
    person.wait("the workshop", lambda now: not now.shows_question(DRIVER_QUESTION))
    guest.key("esc")
    person.look()
    guest.key("esc")
    person.look()
    person.shut_down()


def see_own_camera(guest: Guest, person: Person, network: fake_odd_camera.CameraNetwork) -> None:
    """The driver starts with the PC, but the camera only when a person opens it."""
    camera = network.camera
    guest.expect("on loan to a driver", BOOT_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    for count in (1, 2):
        assert (camera.starts, camera.is_on) == (count - 1, False), "nobody looks"
        person.ask("open the camera")
        person.wait("the picture", lambda now: now.shows_view() and DAY(now))
        person.look()
        assert (camera.starts, camera.is_on) == (count, True)
        guest.key("esc")
        person.wait("the chat", lambda now: not now.shows_view() and not DAY(now))
        is_off(camera)
    person.look()
    person.shut_down()
    assert "[camera]" not in guest.output, "the own driver is enough"


def build_driver(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """A person says yes once. The first program is wrong, so the model corrects it alone."""
    server = network.server
    choose_strong_model(guest, person, server)
    server.conversations.clear()
    broken = fake_driver.in_block("This is the driver.", fake_driver.BROKEN)
    better = fake_driver.in_block("Does the log show an empty slot?", fake_driver.PROGRAM)
    versions = [answer for version in (broken, better, better) for answer in (version, fake_driver.REVIEW)]
    answers = [fake_driver.GUESS, fake_driver.FILES, fake_driver.DESCRIPTION, fake_driver.CHECK, *versions]
    server.first = [in_pieces(answer) for answer in answers]
    log = len(guest.output)

    def choose(place: int, step: str) -> None:
        """Presses the button at this place, and waits for this step."""
        nonlocal log
        for _ in range(place):
            person.press("tab")
        person.press("ret")
        log = guest.expect(f"[workshop] {step}\n", REPLY_TIMEOUT, log)
        person.look()

    person.ask("show hardware")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.press("right")
    choose(1, "Question")  # Build a driver
    assert len(server.conversations) == 1
    assert "on loan" not in guest.output, "nobody agreed yet"
    choose(2, "Runs")  # Yes, build the driver
    kept = log
    asked = [conversation[-1][1] for conversation in server.conversations]
    assert len(asked) == 8
    assert all("08e6:4433" in question for question in asked)
    assert "[workshop] Loading" in guest.output
    assert all(len(conversation) == 1 for conversation in server.conversations), "each is new"
    assert "you review it" in asked[3] and "you review it" in asked[5]
    assert fake_driver.BROKEN.strip() in asked[5]
    assert fake_driver.BROKEN.strip() in asked[6]
    assert "The reader refuses the question." in asked[6]

    network.github.names.clear()
    choose(2, "Works")  # Yes, it works
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, kept)
    assert "[workshop] Stuck" not in guest.output
    person.wait("the question", lambda now: now.shows_question(DRIVER_QUESTION))
    assert not network.github.names, "nobody agreed yet"
    person.press("shift-tab")  # Enter alone says no.
    guest.key("ret")
    # Signing in comes first, and this GitHub cannot prove who it is.
    guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
    person.wait("the workshop", lambda now: not now.shows_question(DRIVER_QUESTION))
    assert (network.github.names, network.github.requests) == (["github.com"], [])
    person.press("tab")
    person.type("It misses my card")
    choose(0, "Runs")
    assert len(server.conversations) == 10
    correction = server.conversations[-2][-1][1]
    assert "The slot is empty." in correction and "It misses my card" in correction
    choose(4, "Stuck")  # Stop
    # The version that worked takes the device again.
    guest.expect("[driver 1] The slot is empty.", REPLY_TIMEOUT, kept)
    guest.key("esc")
    person.look()
    guest.key("esc")
    person.look()
    person.shut_down()


def use_own_driver(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """It starts with its device, and stays while the person begins a new one."""
    log = guest.expect("[driver 1] The slot is empty.", BOOT_TIMEOUT)
    guest.expect("[network] Online", BOOT_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    person.ask("show hardware")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.look()
    person.press("right")
    person.press("ret")  # Build again
    guest.expect("[workshop] Question", REPLY_TIMEOUT, log)
    person.look()
    guest.key("esc")
    person.look()
    assert "saved a view" not in guest.output, "nothing new works yet"

    person.press("right")
    person.press("tab")  # Share
    person.press("tab")
    person.press("ret")  # Remove
    person.look()
    person.press("right")
    person.press("ret")
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)
    person.look()
    guest.key("esc")
    person.look()
    person.shut_down()


def without_own_driver(guest: Guest, person: Person, network: FakeNetwork) -> None:
    guest.expect("[storage] found 0 views", BOOT_TIMEOUT)
    guest.expect("model ready", BOOT_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    person.shut_down()
    assert "[driver 1]" not in guest.output


def build_pci_driver(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The first program lets its device reach for the memory of others, and gets nothing."""
    build_for_card(guest, person, network.server, fake_pci_driver.ESCAPES)
    refused = refused_by_vt_d(guest)
    assert refused and all(f"may not read at {fake_pci_driver.OUTSIDE}" in line for line in refused), refused


def build_pci_driver_without_limits(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The page of the driver gives a hint, and everything else is the same."""
    asked = build_for_card(guest, person, network.server, fake_pci_driver.BROKEN)
    assert all("Nothing on this PC keeps the device from the memory" in question for question in asked)
    assert "devices reach only" not in guest.output


def build_for_card(guest: Guest, person: Person, server: ModelServer, first: str) -> list[str]:
    it = fake_pci_driver
    asked = build_inside(guest, person, server, it, (first, it.PROGRAM))
    assert len(asked) == 8
    assert "The card sent something else." in asked[6]
    return asked


def build_serial_driver(guest: Guest, person: Person, network: FakeNetwork) -> None:
    it = fake_serial_driver
    asked = build_inside(guest, person, network.server, it, (it.PROGRAM,))
    assert len(asked) == 6
    assert "I/O ports 0 (BAR0), which has 8 bytes" in asked[0]


def use_serial_driver(guest: Guest, person: Person, network: FakeNetwork) -> None:
    guest.expect("[driver 1] The port hears itself.", BOOT_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    person.shut_down()


def build_inside(
    guest: Guest, person: Person, server: ModelServer, it: ModuleType, programs: tuple[str, ...]
) -> list[str]:
    """Builds and keeps a driver for a device inside the PC. Returns what the model got."""
    choose_strong_model(guest, person, server)
    server.conversations.clear()
    versions = [
        answer
        for program in programs
        for answer in (fake_driver.in_block("This is the driver.", program), it.REVIEW)
    ]
    answers = [it.GUESS, it.FILES, it.DESCRIPTION, it.CHECK, *versions]
    server.first = [in_pieces(answer) for answer in answers]
    log = len(guest.output)

    person.ask("show hardware")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.press("right")
    person.press("ret")  # Build a driver
    log = guest.expect("[workshop] Question\n", REPLY_TIMEOUT, log)
    person.look()
    assert not refused_by_vt_d(guest), "nobody uses it yet"
    person.press("tab")
    person.press("tab")
    person.press("ret")  # Yes, build the driver
    log = guest.expect("[workshop] Runs\n", REPLY_TIMEOUT, log)
    person.look()
    asked = [conversation[-1][1] for conversation in server.conversations]
    assert all(f"PCI device {it.IDS}" in question for question in asked)

    person.press("tab")
    person.press("tab")
    person.press("ret")  # Yes, it works
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)
    person.wait("the question", lambda now: now.shows_question(DRIVER_QUESTION))
    guest.key("ret")  # Do not share.
    person.wait("the workshop", lambda now: not now.shows_question(DRIVER_QUESTION))
    guest.key("esc")
    person.look()
    guest.key("esc")
    person.look()
    person.shut_down()
    return asked


def use_pci_driver(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The own driver starts with the PC, but the card that has a driver goes first."""
    guest.expect("[driver 1] The card sends and receives.", BOOT_TIMEOUT)
    assert f"[driver 1] Address {fake_pci_driver.ADDRESS}" in guest.output
    guest.expect("[network] Online", REPLY_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    person.ask("show hardware")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.look()
    guest.key("esc")
    person.shut_down()


def go_online_with_pci_driver(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """No other card is there. The network and the driver start a second time."""
    guest.expect("[driver 1] The card sends and receives.", BOOT_TIMEOUT)
    log = guest.expect("[network] Online", REPLY_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    before = person.look()
    person.ask("show network")
    person.wait("the network", lambda now: now != before)
    person.look()
    guest.key("esc")
    for name, states in [("network", ["Online"]), ("driver 1", ["NoDriver", "Online"])]:
        person.wait("the chat", lambda now: not now.shows_setup() and not now.shows_panel())
        person.open_cells()
        person.restart_cell(name, WITH_OWN_DRIVER)
        for state in states:
            log = guest.expect(f"[network] {state}", REPLY_TIMEOUT, log)
        guest.key("esc")
    person.shut_down()


def pci_driver_networks() -> Iterator[FakeNetwork]:
    """The card without a driver is a second one at first, and the only one at last."""
    for _ in ["builds it", "keeps it"]:
        more = VT_D + OBEDIENT + fake_pci_driver.DEVICE
        yield FakeNetwork(server=ModelServer(REMOTE_LIST), more=more)
    yield FakeNetwork(card="rtl8139", server=ModelServer(REMOTE_LIST), more=VT_D)


def unlimited_pci_driver_networks() -> Iterator[FakeNetwork]:
    yield FakeNetwork(server=ModelServer(REMOTE_LIST), more=fake_pci_driver.DEVICE)
    yield FakeNetwork(card="rtl8139", server=ModelServer(REMOTE_LIST))


def in_pieces(text: str) -> list[str]:
    return [text[at : at + 400] for at in range(0, len(text), 400)]


def ask_for_passphrase(guest: Guest, person: Person, image: Path) -> None:
    """The first start of a stick that has keys already."""
    guest.expect("[keys] the keys are Locked", BOOT_TIMEOUT)
    log = guest.expect("[storage] found 0 settings", BOOT_TIMEOUT)
    person.wait("the question for the passphrase", Picture.shows_lock)
    person.press("shift-tab")  # To the layout of the keyboard.
    person.press("ret")
    guest.expect("[storage] saved 1 settings", REPLY_TIMEOUT, log)
    person.type("correct horse\n")
    guest.expect("[keys] the passphrase is wrong", REPLY_TIMEOUT, log)
    assert person.look().shows_lock()
    type_passphrase(person)
    guest.expect("[keys] the keys are Open", REPLY_TIMEOUT, log)
    # Now everything comes that would have been there without keys.
    person.finish_setup()
    guest.expect("[storage] saved 2 settings", REPLY_TIMEOUT, log)
    assert "horse" not in guest.output, "a secret is in the log"
    guest.stop()


def ask_at_every_start(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("[storage] found 2 settings", BOOT_TIMEOUT)
    person.wait("the question for the passphrase", Picture.shows_lock)
    type_passphrase(person)
    guest.expect("[keys] the keys are Open", REPLY_TIMEOUT, log)
    wait_without_setup(person)
    guest.stop()


def start_without_keys(guest: Guest, person: Person, image: Path) -> None:
    guest.expect("[storage] found 2 settings", BOOT_TIMEOUT)
    person.wait("the question for the passphrase", Picture.shows_lock)
    person.type("forgotten")
    person.press("tab")  # To the button that tries it.
    person.press("tab")
    guest.key("ret")
    wait_without_setup(person)
    assert "[keys] the keys are Open" not in guest.output
    person.check_typing()
    # A crash of the chat does not ask again.
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("chat")
    guest.expect("start chat", REPLY_TIMEOUT, log)
    wait_without_setup(person)
    person.shut_down()


def type_passphrase(person: Person) -> None:
    """On a German keyboard."""
    person.type("correct horse ")
    person.press("apostrophe")  # An "ä".
    person.press("ret")


def model_in_the_cloud(guest: Guest, person: Person, network: FakeNetwork) -> None:
    guest.expect("model ready", BOOT_TIMEOUT)
    guest.expect("[network] Online", BOOT_TIMEOUT)
    log = guest.expect("[keys] the keys are Locked", BOOT_TIMEOUT)
    person.continue_without_keys()
    person.finish_setup()
    person.ask("switch keyboard to german")
    person.ask("find models")
    guest.expect("searched the network", REPLY_TIMEOUT, log)
    person.look()
    for _ in range(9):  # Back to the passphrase.
        person.press("shift-tab")
    person.type("correct horse\n")
    guest.expect("[keys] the passphrase is wrong", REPLY_TIMEOUT, log)
    log = guest.expect("[keys] the keys are Locked", REPLY_TIMEOUT, log)
    person.look()
    type_passphrase(person)
    log = guest.expect("[keys] the models of the projects are Looking", REPLY_TIMEOUT, log)
    log = guest.expect("[keys] the keys are Open", REPLY_TIMEOUT, log)
    # Nobody here can prove to be Microsoft, so nobody gets a key.
    log = guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
    log = guest.expect("[keys] the models of the projects are Failed", REPLY_TIMEOUT, log)
    foundry = "evolos.services.ai.azure.com"
    assert (network.github.names, network.github.requests) == ([foundry], [])

    before = person.look()
    # The focus is on the first model that has a key.
    person.press("ret")
    person.wait("the question", lambda now: now.shows_question(CLOUD_QUESTION))
    person.press("right")
    person.press("ret")
    assert person.look() != before
    person.close_setup()

    # This Mistral cannot prove who it is, so it gets no key and no question.
    person.ask("Hello")
    log = guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
    person.wait("the answer of this PC", lambda now: now.answer_lines() == len(LIST))
    assert (network.github.names, network.github.requests) == ([foundry, "api.mistral.ai"], [])

    person.look()
    person.open_cells()
    person.restart_cell("keys")
    guest.expect("[keys] the keys are Locked", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_panel())
    person.look()
    person.ask("Again")
    person.wait("another answer", lambda now: now.answer_lines() == 2 * len(LIST))
    assert len(network.github.names) == 2
    for secret in ("horse", "mistral-key", "foundry-key", "project-key"):
        assert secret not in guest.output, "a secret is in the log"


def into_the_internet(guest: Guest, person: Person, network: FakeNetwork) -> None:
    log = guest.expect("[network] Online", BOOT_TIMEOUT)
    person.finish_setup()
    line = guest.expect("[clock] time from the network", REPLY_TIMEOUT)
    # The rest of the line can come a moment later.
    guest.expect("\n", REPLY_TIMEOUT, line)
    check_time(guest.output)
    assert network.targets == {
        ("255.255.255.255", 67),
        (ROUTER, 53),
        (ANSWER, 443),
        *((address, fake_time.PORT) for address in fake_time.SERVERS.values()),
    }
    network.send_garbage()
    guest.do("set_link net off")
    log = guest.expect("[network] NoCable", REPLY_TIMEOUT, log)
    guest.do("set_link net on")
    log = guest.expect("[network] Online", REPLY_TIMEOUT, log)

    person.type("check network\n")
    log = guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
    assert (network.github.names, network.github.requests) == (["github.com"], [])
    person.close_setup()

    network.has_internet = False
    person.type("check network\n")
    log = guest.expect("[network] NoInternet", REPLY_TIMEOUT, log)
    network.has_internet = True
    log = guest.expect("[network] Online", REPLY_TIMEOUT, log)
    person.close_setup()

    for name in (DRIVERS[network.card], "network"):
        person.wait("the chat", lambda now: not now.shows_panel())
        person.look()
        person.open_cells()
        person.restart_cell(name)
        log = guest.expect(f"start {name}", REPLY_TIMEOUT, log)
        log = guest.expect("[network] Online", REPLY_TIMEOUT, log)
        guest.key("esc")


def wrong_clock(guest: Guest, person: Person, network: FakeNetwork) -> None:
    guest.expect("[clock] time from the network", BOOT_TIMEOUT)
    person.finish_setup()
    person.type("check network\n")
    # The certificate of this GitHub is valid now, but nobody trusts it.
    guest.expect("[fetcher] Identity", REPLY_TIMEOUT)
    assert "[fetcher] Date" not in guest.output
    assert (network.github.names, network.github.requests) == (["github.com"], [])


def with_firmware_random(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """Encrypted connections work without the processor, to the internet and to a device."""

    def connect(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
        guest.expect("[manager] random numbers come from the firmware", BOOT_TIMEOUT)
        log = guest.expect("[network] Online", BOOT_TIMEOUT)
        person.wait("the chat", lambda now: not now.shows_setup())
        person.type("check network\n")
        # It gets this far only if the connection is encrypted.
        guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
        person.close_setup()
        switch_light(guest, person, device, own)
        assert "no secure random numbers" not in guest.output

    start_paired(guest, person, network, connect)


def without_random(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """An encrypted connection needs numbers that nobody can guess."""
    guest.expect("[fetcher] this PC offers no secure random numbers", BOOT_TIMEOUT)
    log = guest.expect("[network] Online", BOOT_TIMEOUT)
    person.finish_setup()
    person.type("check network\n")
    guest.expect("[fetcher] Random", REPLY_TIMEOUT, log)
    assert (network.github.names, network.github.requests) == ([], [])


def check_time(log: str) -> None:
    line = r"started at (\d+) ms, (\d) servers agree, corrected by (-?\d+) ms\n"
    started, servers, correction = map(int, re.search(line, log).groups())
    assert servers == 2, log
    age = time.time() + fake_time.AHEAD - started / 1000
    assert 0 < age < BOOT_TIMEOUT + REPLY_TIMEOUT, age
    # The clock of a PC only knows whole seconds.
    assert abs(correction / 1000 - fake_time.AHEAD) < 5, correction


def own_address(guest: Guest, person: Person, network: FakeNetwork) -> None:
    first, second = "192.168.76.20", "192.168.76.21"
    log = guest.expect("[network] NoAddress", BOOT_TIMEOUT)
    person.finish_setup()
    person.set_address(first, agree=False)
    person.set_address(second, agree=True)
    log = guest.expect("[network] Online", REPLY_TIMEOUT, log)
    assert network.senders == {"0.0.0.0", second}, network.senders

    person.look()
    person.close_setup()
    person.open_cells()
    person.restart_cell("network")
    log = guest.expect("start network", REPLY_TIMEOUT, log)
    guest.expect("[network] Online", REPLY_TIMEOUT, log)
    assert network.senders == {"0.0.0.0", second}, network.senders


def refused_by_vt_d(guest: Guest) -> list[str]:
    return re.findall(r"device \S+ may not .*", guest.output)


def without_wifi_card(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """QEMU has none that EvolOS knows, so this is all that can be seen here."""
    guest.expect("[wifi] no Wi-Fi card", BOOT_TIMEOUT)
    guest.expect("[network] Online", BOOT_TIMEOUT)
    person.finish_setup()
    person.ask("show network")
    person.wait("EvolOS Setup", Picture.shows_setup)
    section = person.look()
    person.close_setup()
    person.ask("join wifi")
    person.wait("the same section", lambda now: now == section)
    person.close_setup()

    person.look()
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("wifi")
    log = guest.expect("start wifi", REPLY_TIMEOUT, log)
    log = guest.expect("[wifi] no Wi-Fi card", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.look()
    person.ask("check network")
    guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
    person.close_setup()
    assert "[network] NoCable" not in guest.output, "the cable stays in use"
    person.shut_down()


def with_limits(scene: Callable, crashes: bool = False) -> Callable:
    """Plays it on a PC with VT-d. Devices ask for nothing else, unless their
    driver crashes while they are busy."""

    def play_limited(guest: Guest, person: Person, *around: object) -> None:
        guest.expect("devices reach only the memory of their drivers", BOOT_TIMEOUT)
        scene(guest, person, *around)
        refused = refused_by_vt_d(guest)
        assert crashes or not refused, refused

    return play_limited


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

    person.finish_setup()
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


def ask_to_install(person: Person) -> None:
    """The question is about the second disk."""
    person.look()
    person.ask("install evolos")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.look()
    for key in TO_THE_SECOND_DISK:
        person.press(key)
    person.look()


def agree_to_install(guest: Guest, person: Person) -> int:
    log = len(guest.output)
    ask_to_install(person)
    person.press("shift-tab")
    person.press("ret")
    return guest.expect("a person chose QEMU NVMe Ctrl for EvolOS", REPLY_TIMEOUT, log)


def install(guest: Guest, person: Person, disks: LargeDisks) -> None:
    stick = person.shot.with_name("stick.img")
    guest.expect("[storage] found 0 settings", BOOT_TIMEOUT)
    person.continue_without_keys()
    person.finish_setup()
    person.look()
    log = len(guest.output)
    person.ask("switch keyboard to german")
    guest.expect("[storage] saved 2 settings", REPLY_TIMEOUT, log)
    ask_to_install(person)
    person.press("ret")
    person.look()
    guest.stop()
    assert disks.is_unchanged(0) and disks.is_unchanged(1), "nobody agreed"
    assert "a person chose" not in guest.output

    guest.cut_power(has_stick=True)
    guest.expect("[storage] found 2 settings", BOOT_TIMEOUT)
    person.continue_without_keys()
    wait_without_setup(person)
    agree_to_install(guest, person)
    disks.wait_for_writes(1)
    guest.stop()
    assert "installation: " not in guest.output, "the power went too late"
    assert disks.is_unchanged(0)
    assert disks.is_empty(1), "half an installation would start"

    guest.cut_power(has_stick=True)
    guest.expect("[storage] found 2 settings", BOOT_TIMEOUT)
    person.continue_without_keys()
    wait_without_setup(person)
    log = agree_to_install(guest, person)
    guest.expect("[install] installation: Ok(())", BOOT_TIMEOUT, log)
    person.look()
    guest.stop()
    assert disks.is_unchanged(0)
    copy = person.shot.with_name("copy.img")
    disks.copy_system(1, copy)
    original, installed = Volume(stick).files()[0], Volume(copy).files()[0]
    assert original.keys() == installed.keys()
    different = {name for name in original if original[name] != installed[name]}
    assert WITH_AN_ID <= different <= WITH_AN_ID | {HARDWARE}, different
    for name in WITH_AN_ID:
        (old_ids, old), (new_ids, new) = saved_records(original[name]), saved_records(installed[name])
        assert old == new and len(new_ids) == 1 and not old_ids & new_ids, name
    # EvolOS can write it anew meanwhile.
    assert installed[HARDWARE].startswith(REPORT)
    assert "keyboard german" in read_settings(copy).splitlines()

    before = stick.read_bytes()
    guest.cut_power(has_stick=False)
    log = guest.expect("is open for what you save", BOOT_TIMEOUT)
    log = guest.expect("[storage] found 2 settings", REPLY_TIMEOUT, log)
    person.continue_without_keys()
    switch_to_us(person)
    guest.expect("[storage] saved 2 settings", REPLY_TIMEOUT, log)
    guest.stop()
    disks.copy_system(1, copy)
    assert "keyboard us" in read_settings(copy).splitlines()
    assert stick.read_bytes() == before
    assert disks.is_unchanged(0)
    take_keys(guest, person, disks, copy)


def take_keys(guest: Guest, person: Person, disks: LargeDisks, copy: Path) -> None:
    """EvolOS runs from the disk, and a stick with other keys comes."""
    folder = person.shot.with_name("other")
    (folder / "EVOLOS").mkdir(parents=True)
    shutil.copyfile(OTHER_KEYS, folder / "EVOLOS" / "keys.kdbx")
    stick = person.shot.with_name("other.img")
    write_image(folder, stick)
    before = stick.read_bytes()

    guest.cut_power(has_stick=False)
    log = guest.expect("[keys] the keys are Locked", BOOT_TIMEOUT)
    person.continue_without_keys()
    wait_without_setup(person)
    guest.plug_stick(stick)
    guest.expect("a stick has other keys", REPLY_TIMEOUT, log)
    person.ask("find models")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.look()
    for key in TO_THE_OTHER_KEYS:
        person.press(key)
    person.look()
    person.press("shift-tab")
    person.press("ret")
    log = guest.expect("[storage] the disk has new keys", REPLY_TIMEOUT, log)
    person.look()
    guest.stop()
    disks.copy_system(1, copy)
    keys = [data for name, data in Volume(copy).files()[0].items() if "KDB" in name]
    assert keys == [OTHER_KEYS.read_bytes()]
    assert stick.read_bytes() == before
    assert disks.is_unchanged(0)


def read_report(stick: Path) -> str:
    data = stick.read_bytes()
    return data[find_report(data) :][:REPORT_BYTES].decode()


def find_report(data: bytes) -> int:
    """The program that writes it contains the same words, but also zeros."""
    return next(at for at in blocks(data, REPORT) if 0 not in data[at : at + REPORT_BYTES])


def find_saved(data: bytes) -> int:
    """The programs that write it contain the same words, but without a checksum behind them."""
    return next(at for at in blocks(data, SAVED) if is_copy(data, at))


def is_copy(data: bytes, at: int) -> bool:
    size, checksum = struct.unpack_from("<II", data, at + 40)
    if size > SAVED_BYTES:
        return False
    content = data[at + 48 : at + 48 + size]
    return zlib.crc32(data[at : at + 44] + content) == checksum


def blocks(data: bytes, start: bytes) -> Iterator[int]:
    return (at for at in range(0, len(data), 512) if data.startswith(start, at))


def other_files(data: bytes) -> bytes:
    """What EvolOS must never write to."""
    for find, size in ((find_saved, SAVED_BYTES), (find_report, REPORT_BYTES)):
        at = find(data)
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
    guest.expect("[devices] found 0 devices", REPLY_TIMEOUT)
    person.finish_setup()
    guest.expect("[storage] saved 1 settings", REPLY_TIMEOUT)
    person.wait("a warning", Picture.has_warning)
    person.switch_keyboard()
    log = len(guest.output)
    person.ask("switch keyboard to german")
    guest.expect("[storage] saved 2 settings", REPLY_TIMEOUT, log)
    guest.expect("[storage] saved the hardware report", REPLY_TIMEOUT)
    guest.stop()
    report = read_report(image)
    for words in ("\nModel: QEMU", "\nNo driver yet\n", "USB controller: ", ", driver usb\n"):
        assert words in report, report
    shutil.copyfile(image, image.with_suffix(".old"))


def keep_settings(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("[storage] found 2 settings", BOOT_TIMEOUT)
    switch_to_us(person)
    guest.expect("[storage] saved 2 settings", REPLY_TIMEOUT, log)
    guest.stop()

    new, old = image.read_bytes(), image.with_suffix(".old").read_bytes()
    assert new != old
    assert other_files(new) == other_files(old), "other files are changed"
    start = find_saved(new)
    end = start + SAVED_BYTES
    with image.open("r+b") as disk:
        disk.seek(start + new[start:end].index(b"keyboard us"))
        disk.write(b"KEY")


def survive_faults(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("[storage] found 2 settings", BOOT_TIMEOUT)
    wait_without_setup(person)
    guest.pull_stick()
    log = guest.expect(": gone", REPLY_TIMEOUT, log)
    switch_to_us(person)
    guest.plug_stick(image)
    guest.expect("[storage] saved 2 settings", REPLY_TIMEOUT, log)
    guest.stop()
    assert b"keyboard us" in image.read_bytes()


def switch_to_us(person: Person) -> None:
    """Fails if the layout is not German before."""
    wait_without_setup(person)
    german = person.write_key("y")
    person.ask("switch keyboard to us")
    assert person.write_key("z") == german


def wait_without_setup(person: Person) -> None:
    """Whoever has finished Setup never sees it again by itself."""

    def is_ready(now: Picture) -> bool:
        assert not now.shows_setup()
        return now.has_warning()

    person.wait("a warning", is_ready)


def saved_record(counter: int, settings: str) -> bytes:
    content = settings.encode()
    start = SAVED.ljust(16, b"\0") + bytes(16) + struct.pack("<QI", counter, len(content))
    return start + struct.pack("<I", zlib.crc32(start + content)) + content


def read_settings(image: Path) -> str:
    """What was saved last."""
    data = image.read_bytes()
    data = data[find_saved(data) :][:SAVED_BYTES]
    newest = max(blocks(data, SAVED), key=lambda at: struct.unpack_from("<Q", data, at + 32))
    size = struct.unpack_from("<I", data, newest + 40)[0]
    return data[newest + 48 :][:size].decode()


def saved_records(data: bytes) -> tuple[set[bytes], list[tuple[int, bytes]]]:
    """The ids, and the number and content of each."""
    ids, found = set(), []
    for at in blocks(data, SAVED):
        ids.add(data[at + 16 : at + 32])
        counter, size = struct.unpack_from("<QI", data, at + 32)
        found.append((counter, data[at + 48 :][:size]))
    assert found
    return ids, found


def choose_model(folder: Path, model: Path) -> None:
    folder.mkdir()
    shutil.copyfile(model, folder / "MODEL1.GGU")
    choice = CHOICE.format(size=model.stat().st_size, memory=1)
    (folder / "SETTINGS.DAT").write_bytes(saved_record(1, choice).ljust(SAVED_BYTES, b"\0"))


def change_choice(image: Path, counter: int, size: int, memory: int) -> None:
    with image.open("r+b") as disk:
        disk.seek(find_saved(image.read_bytes()))
        disk.write(saved_record(counter, CHOICE.format(size=size, memory=memory)))


def answer_as(guest: Guest, person: Person, log: int, answer: list[str]) -> None:
    guest.expect("model ready", BOOT_TIMEOUT, log)
    answer_next(person, 0, answer)


def answer_next(person: Person, lines: int, answer: list[str]) -> int:
    """Returns the lines of all answers so far."""
    person.ask("Hello")
    lines += len(answer)
    person.wait("the answer", lambda now: now.answer_lines() >= lines)
    assert person.look().answer_lines() == lines
    return lines


def start_chosen_model(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("load chosen-1.5, ", BOOT_TIMEOUT)
    guest.expect("model ready", BOOT_TIMEOUT, log)
    lines = answer_next(person, 0, REMOTE_LIST)

    # EvolOS recommends the included model above the list, because it is stronger.
    steps = ["tab"] * 7
    person.use_model([*steps, "ret"], INCLUDED)
    lines = answer_next(person, lines, LIST)
    assert "model chosen-1.5\n" not in read_settings(image)
    person.use_model([*steps, "ret", "tab", "ret"], "chosen-1.5")
    answer_next(person, lines, REMOTE_LIST)
    assert "model chosen-1.5\n" in read_settings(image)
    starts = [guest.output.count(f"start {name}\n") for name in ("chat", "model")]
    assert starts == [1, 3], starts
    guest.stop()
    change_choice(image, counter=1 << 8, size=image.with_name(CHOSEN).stat().st_size, memory=1 << 20)


def without_enough_memory(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("chosen-1.5 cannot run: memory", BOOT_TIMEOUT)
    answer_as(guest, person, log, LIST)
    guest.stop()
    change_choice(image, counter=1 << 16, size=1, memory=1)


def without_chosen_file(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("chosen-1.5 cannot run: missing", BOOT_TIMEOUT)
    answer_as(guest, person, log, LIST)
    guest.stop()
    chosen = image.with_name(CHOSEN).read_bytes()
    change_choice(image, counter=1 << 24, size=len(chosen), memory=1)
    at = image.read_bytes().index(chosen)
    with image.open("r+b") as disk:
        disk.seek(at)
        disk.write(b"no model")


def with_a_damaged_file(guest: Guest, person: Person, image: Path) -> None:
    log = guest.expect("load chosen-1.5, ", BOOT_TIMEOUT)
    log = guest.expect(f"{INCLUDED} takes over", BOOT_TIMEOUT, log)
    answer_as(guest, person, log, LIST)
    settings = read_settings(image)
    assert "model chosen-1.5\n" in settings, "the next start tries it again"
    assert "storage.file.1 chosen-1.5 " in settings, "the file stays"
    guest.stop()


def use_device(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, switch_light)


def install_firmware(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The signed file lies on the stick, and a person installs it."""
    file = person.shot.parent / "stick" / "EVOLOS" / NEW_FIRMWARE
    file.write_bytes(network.device.pack("0.8.0"))
    start_paired(guest, person, network, update_device)


def start_paired(guest: Guest, person: Person, network: FakeNetwork, then: Callable) -> None:
    """Pairs like tools/pair.py: with the files of a stick that was used once."""
    guest.expect("[devices] found 0 devices", BOOT_TIMEOUT)
    person.finish_setup()
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT)
    person.shut_down()
    guest.stop()

    folder = person.shot.parent
    image, saved, device = folder / "stick.img", folder / "kept" / "SAVED", network.device
    assert read_saved(image, saved)
    own = pair(saved)
    # As pairing over USB does it: the device takes what this EvolOS signs.
    device.trust(pair(saved, "publisher"))
    assert "Added" in pair(saved, "Balcony", device.key, f"{DEVICE}:{DEVICE_PORT}")
    write_image(folder / "stick", image, saved)
    guest = Guest(image, folder, devices=network.devices(), keeps=True)
    try:
        then(guest, Person(guest, folder), device, own)
    except Exception:
        print(guest.output[-6000:])
        if guest.is_running():
            guest.screenshot(FAILED)
        raise
    finally:
        guest.stop()


def pair(saved: Path, *arguments: str) -> str:
    cargo = [find_cargo(), "run", "--quiet", "--locked", "--target", host_target()]
    command = [*cargo, "--package", "evolos-devices", "--example", "pair", "--"]
    file = str(saved / "DEVICES.DAT")
    return subprocess.run([*command, file, *arguments], cwd=ROOT, check=True, capture_output=True, encoding="utf-8").stdout.strip()


def update_device(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    guest.expect("[devices] found 1 devices", BOOT_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    device.own(own, "observe,control,develop")
    person.wait("a visit", lambda _: device.visits > 0)
    before = person.look()
    person.ask("update balcony")
    person.wait("the page of the device", lambda now: now != before)
    person.look()
    for _ in ["All devices", "Use these functions"]:
        person.press("tab")
    person.press("ret")
    person.look()
    # Without the right to change the setup, nothing can be installed.
    for _ in ["All devices", "Tags", "parts", LIGHT, "Observe", "Control", "Change the setup"]:
        person.press("tab")
    person.press("ret")
    person.look()
    assert device.firmware() == "0.7.0", "nobody agreed yet"
    for _ in ["Change the name", "Change the Wi-Fi", "Never", "When I say so", "By itself", "Install"]:
        person.press("tab")
    person.press("ret")
    person.look()
    person.wait("the new firmware", lambda _: device.firmware() == "0.8.0")
    before, visits = person.look(), device.visits
    person.wait("a visit after the restart", lambda _: device.visits > visits)
    person.wait("the new version on the page", lambda now: now != before)
    person.look()
    # Back to the list, and to the chat.
    for _ in range(2):
        person.press("esc")
    person.shut_down()


def switch_light(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    guest.expect("[devices] found 1 devices", BOOT_TIMEOUT)
    # The device does not know this EvolOS yet, so it tells nothing.
    person.wait("the chat", lambda now: not now.shows_setup())
    person.look()
    assert device.visits == 0
    device.own(own, "observe,control,develop")
    person.wait("a visit", lambda _: device.visits > 0)

    # Until a person has seen the functions and gives the right, nothing happens.
    before = person.look()
    person.ask("show devices")
    person.wait("the devices", lambda now: now != before)
    person.look()
    person.ask("balc")  # Finds it and opens it.
    person.look()
    for _ in ["All devices", "Use these functions"]:
        person.press("tab")
    person.press("ret")
    person.look()
    for _ in ["All devices", "Tags", "parts", LIGHT, "Observe", "Control"]:
        person.press("tab")
    person.press("ret")
    person.look()
    connect_fan(person, device)
    person.guest.key("esc")
    person.wait("the list", lambda _: True)
    person.look()
    person.guest.key("esc")
    person.look()

    log = len(guest.output)
    person.ask(f"turn on the {LIGHT}")
    person.look()
    assert not device.light_is_on(), "nobody agreed yet"
    person.use_card(1)
    guest.expect("[devices] measured on", REPLY_TIMEOUT, log)
    assert device.light_is_on()
    person.shut_down()


def pair_over_usb(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """Only the port is known at first. After pairing, the cable carries nothing more."""
    log = guest.expect("waits for a person", BOOT_TIMEOUT)
    person.finish_setup()
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT)
    before = person.look()
    person.ask("show devices")
    person.wait("the devices", lambda now: now != before)
    person.look()
    person.press("tab")
    person.press("ret")  # Find out
    guest.expect(": EvolOS Embedded", REPLY_TIMEOUT, log)
    person.look()
    person.press("tab")
    person.press("ret")  # Pair
    person.look()
    person.type("balcony")
    person.press("tab")
    person.type("home")
    person.press("tab")
    person.type("a long password")
    assert network.device.visits == 0
    person.press("ret")
    guest.expect("[devices] paired a device", REPLY_TIMEOUT, log)
    person.wait("a visit over the network", lambda _: network.device.visits > 0)
    assert (DEVICE_6, DEVICE_PORT) in network.targets, "it uses IPv6"
    assert (DEVICE, DEVICE_PORT) not in network.targets, "and needs no IPv4"
    person.look()
    person.guest.key("esc")
    person.look()
    person.guest.key("esc")
    person.look()
    person.ask("start a unit")
    person.look()
    log = len(guest.output)
    person.type("home")
    person.press("ret")
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT, log)
    person.look()
    person.guest.key("esc")
    person.look()
    person.shut_down()


@contextlib.contextmanager
def neighbor(image: Path, folder: Path, network: FakeNetwork) -> Iterator[Guest]:
    """The second computer. If something fails, it can be the one that shows why."""
    second = Guest(image, folder, devices=network.neighbor.devices(), keeps=True)
    try:
        yield second
    except Exception:
        report(second, folder, FAILED.with_stem(f"{FAILED.stem}-second"))
        raise
    finally:
        second.stop()


def join_a_unit(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """Two computers find each other, two people compare the digits, and the second
    one keeps a copy, also after a restart."""
    folder = person.shot.parent / "second"
    folder.mkdir()
    image = folder / "stick.img"
    write_image(person.shot.parent / "stick", image)
    with neighbor(image, folder, network) as second:
        other = Person(second, folder)
        both = (person, other)
        for one in both:
            one.guest.expect("[storage] saved the list of devices", BOOT_TIMEOUT)
            one.finish_setup()
            one.guest.expect("[network] Online", REPLY_TIMEOUT)
            one.look()
        person.ask("start a unit")
        person.look()
        person.type("home")
        person.press("ret")
        guest.expect("[network] others can connect: true", REPLY_TIMEOUT)
        person.look()
        person.press("tab")
        person.press("ret")  # The unit
        person.look()
        person.press("shift-tab")
        person.press("ret")  # Let another EvolOS join
        person.look()
        person.type("kitchen")
        person.press("ret")
        guest.expect("[devices] joining: Allowed", REPLY_TIMEOUT)

        other.ask("join a unit")
        found = second.expect("[devices] found a unit", REPLY_TIMEOUT)
        second.expect("[devices] searched for units", REPLY_TIMEOUT, found)
        other.look()
        other.press("shift-tab")
        other.press("ret")
        for one in both:
            one.guest.expect("two people compare digits", REPLY_TIMEOUT)
        shown = [one.look().part(*DIGITS) for one in both]
        assert shown[0] == shown[1], "the same digits"
        assert TEXT in shown[0], "there are digits"
        for one in both:
            one.press("tab")
            one.guest.key("ret")
        for one in both:
            one.guest.expect("[devices] joining: Joined", REPLY_TIMEOUT)
        guest.expect("other managers: 1, connected: 1, up to date: 1", REPLY_TIMEOUT)
        for _ in ["the dialog", "the list"]:
            other.look()
            second.key("esc")
        other.look()
        other.shut_down()
        assert b"kitchen" in image.read_bytes(), "the copy is on its stick"

    log = guest.expect("other managers: 1, connected: 0", REPLY_TIMEOUT)
    with neighbor(image, folder, network) as second:
        second.expect("connected: 1, up to date: 1", BOOT_TIMEOUT)
        guest.expect("connected: 1, up to date: 1", REPLY_TIMEOUT, log)
        assert "others can connect" not in second.output, "nobody can call a passive one"
        other = Person(second, folder)
        other.look()
        log, there = len(guest.output), len(second.output)
        take_over(other)
        second.expect("others can connect: true", REPLY_TIMEOUT, there)
        second.expect("connected: 1, up to date: 1", REPLY_TIMEOUT, there)
        second.expect("[storage] saved the list of devices", REPLY_TIMEOUT, there)
        guest.expect("changing the active manager: Done", REPLY_TIMEOUT, log)
        guest.expect("others can connect: false", REPLY_TIMEOUT, log)
        log = guest.expect("connected: 1, up to date: 1", REPLY_TIMEOUT, log)

    # The new active manager loses its power, and the first one takes over again.
    log = guest.expect("other managers: 1, connected: 0", REPLY_TIMEOUT, log)
    for _ in ["the dialog", "the list"]:
        person.look()
        guest.key("esc")
    person.look()
    take_over(person)
    with neighbor(image, folder, network) as second:
        second.expect("another manager has taken over", BOOT_TIMEOUT)
        second.expect("connected: 1, up to date: 1", REPLY_TIMEOUT)
        guest.expect("connected: 1, up to date: 1", REPLY_TIMEOUT, log)
        Person(second, folder).look()
    sent = b"".join(network.passed + network.neighbor.passed)
    assert b"home" in sent, "the name of the unit is known to all"
    assert b"kitchen" not in sent, "everything else is encrypted"


def take_over(person: Person) -> None:
    """The EvolOS in front of the person becomes the active manager."""
    log = len(person.guest.output)
    person.ask("take over the devices")
    person.look()
    person.press("tab")
    person.guest.key("ret")
    person.guest.expect("changing the active manager: Done", REPLY_TIMEOUT, log)


def connect_fan(person: Person, device: FakeDevice) -> None:
    """Changes the setup of the device on its page."""
    person.press("tab")
    person.press("ret")  # Change the setup
    person.look()
    for _ in ["Control", "Observe", "Add a connection"]:
        person.press("shift-tab")
    person.press("ret")
    person.look()
    person.type("fan")
    for _ in ["Switch", "Contact", "I2C bus", "Pin"]:
        person.press("tab")
    person.type("5")
    assert not device.is_used(5)
    person.press("ret")
    person.wait("the fan at its pin", lambda _: device.is_used(5))
    person.look()


USB = (
    "-device", "usb-kbd",
    "-device", "usb-mouse",
    "-chardev", "null,id=machine",
    "-device", "usb-serial,chardev=machine,always-plugged=on",
)
VT_D = vt_d()
# A virtual card ignores VT-d otherwise.
OBEDIENT = tuple(
    part
    for option in ("disable-legacy=on", "iommu_platform=on")
    for part in ("-global", f"virtio-net-pci.{option}")
)

# Several parts use the same stick one after another, and it keeps what they write.
SCENES = [
    ("starts, types and shuts down without a model", without_model, None, ()),
    ("does the same with a driver that is a program", driver_as_program, None, ()),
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
        "uses two lines at the same time, and passes nothing from one to the other",
        in_two_networks,
        None,
        TwoLines,
    ),
    (
        "makes no loop with two lines into the same network",
        in_one_network,
        None,
        lambda: TwoLines(is_one_network=True),
    ),
    (
        "believes time servers if the clock of the PC cannot be right",
        wrong_clock,
        None,
        lambda: FakeNetwork(clock="2020-01-01"),
    ),
    (
        "does not connect to the internet without secure random numbers",
        without_random,
        None,
        lambda: FakeNetwork(has_random=False),
    ),
    (
        "does the same if the firmware may use a processor that nobody trusts",
        without_random,
        None,
        lambda: FakeNetwork(more=(*FIRMWARE_RANDOM, *OLD_AMD)),
    ),
    (
        "connects with random numbers of the firmware if the processor has none",
        with_firmware_random,
        None,
        lambda: FakeNetwork(device=FakeDevice(), has_random=False, more=FIRMWARE_RANDOM),
    ),
    (
        "uses its own address only after a person agrees",
        own_address,
        None,
        lambda: FakeNetwork(assigns=False),
    ),
    (
        "stays online by cable without a Wi-Fi card, also if the cell for Wi-Fi restarts",
        without_wifi_card,
        None,
        FakeNetwork,
    ),
    (
        "lets a stronger model in the network answer, and answers alone without it",
        strong_model,
        {"answer": LIST},
        lambda: FakeNetwork(server=ModelServer(REMOTE_LIST)),
    ),
    (
        "answers a question about the open view, uses it and changes it",
        ask_in_view,
        {"answer": LIST},
        lambda: FakeNetwork(server=ModelServer(REMOTE_LIST)),
    ),
    (
        "plays a card game that a stronger model builds, corrects and shares in parts",
        play_cards,
        {"answer": LIST},
        lambda: FakeNetwork(server=ModelServer(REMOTE_LIST), more=("-device", "usb-tablet")),
    ),
    (
        "builds a driver with a stronger model after one yes, keeps it and removes it",
        (build_driver, use_own_driver, without_own_driver),
        {"answer": LIST},
        lambda: FakeNetwork(
            server=ModelServer(REMOTE_LIST), more=fake_driver.DEVICE + fake_pci_driver.DEVICE
        ),
    ),
    (
        "builds a driver for a PCI device that reaches only its own memory, and goes online with it",
        (
            with_limits(build_pci_driver, crashes=True),
            with_limits(use_pci_driver),
            with_limits(go_online_with_pci_driver),
        ),
        {"answer": LIST},
        pci_driver_networks().__next__,
    ),
    (
        "builds the same driver on a PC without VT-d after a hint, and goes online with it",
        (build_pci_driver_without_limits, go_online_with_pci_driver),
        {"answer": LIST},
        unlimited_pci_driver_networks().__next__,
    ),
    (
        "builds a driver for a serial port inside the PC that has only I/O ports",
        (build_serial_driver, use_serial_driver),
        {"answer": LIST},
        lambda: FakeNetwork(server=ModelServer(REMOTE_LIST), more=fake_serial_driver.DEVICE),
    ),
    (
        "opens the keys with a passphrase, and shows them to nobody but the real provider",
        model_in_the_cloud,
        {"answer": LIST},
        FakeNetwork,
    ),
    (
        "keeps settings through power cuts, damage and a stick that is pulled out",
        (set_settings, keep_settings, survive_faults),
        None,
        (),
    ),
    (
        "finds a paired device again, and switches it only after a person agrees",
        use_device,
        None,
        lambda: FakeNetwork(device=FakeDevice()),
    ),
    (
        "installs new firmware from the stick on a device after a person starts it",
        install_firmware,
        None,
        lambda: FakeNetwork(device=FakeDevice()),
    ),
    (
        "pairs a device over USB, and then uses it over the network",
        pair_over_usb,
        None,
        lambda: FakeNetwork("e1000e", device=FakeDevice(has_cable=True)),
    ),
    (
        "joins the unit of another computer, keeps a copy of its list, and takes over",
        join_a_unit,
        None,
        lambda: FakeNetwork(neighbor=FakeNetwork("e1000e")),
    ),
    (
        "changes the model while the chat goes on, or says why it cannot",
        (
            start_chosen_model,
            without_enough_memory,
            without_chosen_file,
            with_a_damaged_file,
        ),
        {"answer": LIST},
        (),
    ),
    (
        "asks for the passphrase of the keys before everything else, and goes on without it",
        (ask_for_passphrase, ask_at_every_start, start_without_keys),
        None,
        (),
    ),
    (
        "shows what is on NVMe disks and changes nothing there",
        read_disks,
        None,
        FakeDisks,
    ),
    (
        "reads disks and USB while VT-d limits the devices",
        with_limits(read_disks),
        None,
        lambda: FakeDisks(more=VT_D),
    ),
    (
        "finds the way into the internet while VT-d limits a network card of Intel",
        with_limits(into_the_internet),
        None,
        lambda: FakeNetwork("e1000e", more=VT_D),
    ),
    (
        "finds the way into the internet while VT-d limits a virtual network card",
        with_limits(into_the_internet),
        None,
        lambda: FakeNetwork(more=VT_D + OBEDIENT),
    ),
    (
        "shows the picture of a USB camera, and only while a person looks",
        see_camera,
        None,
        FakeCamera,
    ),
    (
        "shows the picture of a USB camera that sends in bulk",
        see_camera,
        None,
        lambda: FakeCamera(is_bulk=True),
    ),
    (
        "builds a driver for a camera that does not follow the standard, and shows its picture",
        (build_camera_driver, see_own_camera),
        {"answer": LIST},
        lambda: fake_odd_camera.CameraNetwork(ModelServer(REMOTE_LIST)),
    ),
    (
        "installs itself only on the disk that a person chose, and starts from there",
        install,
        None,
        LargeDisks,
    ),
    (
        "answers, and goes on after crashes of the USB driver and the chat",
        talking,
        {"answer": LIST},
        USB,
    ),
    (
        "goes on after the same crashes while VT-d limits the devices",
        with_limits(talking, crashes=True),
        {"answer": LIST},
        USB + VT_D,
    ),
    (
        "lets the model switch off only if a person agrees",
        model_acts,
        {"answer": SHUT_DOWN},
        (),
    ),
    (
        "opens a view that the model builds, and keeps what a person did in it",
        make_view,
        {"answer": VIEW, "knows_pairs": True},
        (),
    ),
    (
        "keeps a view through a power cut, and opens it from the menu and by its name",
        (keep_view, find_view),
        {"answer": VIEW, "knows_pairs": True},
        ("-device", "usb-tablet"),
    ),
    (
        "shares a view only after a person agrees, and only with the real GitHub",
        share_view,
        {"answer": VIEW, "knows_pairs": True},
        FakeNetwork,
    ),
    (
        "opens a web page after a person agrees, keeps it, and survives its end",
        (open_page, find_page),
        None,
        lambda: FakeNetwork(internet=FakeSite, more=("-device", "usb-tablet")),
    ),
    (
        "runs the scripts of a web page only if a person allows it, and stops them at a limit",
        (allow_scripts, find_scripts),
        None,
        lambda: FakeNetwork(internet=FakeSite, more=("-device", "usb-tablet")),
    ),
    (
        "opens a ready-made view that the model fills in",
        open_ready_made,
        {"answer": READY_MADE, "knows_pairs": True},
        (),
    ),
    (
        "goes on after a crash of the model in the middle of an answer",
        crash_while_answering,
        {"answer": ENDLESS, "endless": True, "effort": 1 << 15},
        (),
    ),
]


def report(guest: Guest, folder: Path, picture: Path) -> None:
    print(guest.output[-6000:])
    if guest.process.poll() is None:
        guest.screenshot(folder / picture.name)
        shutil.copyfile(folder / picture.name, picture)
        print(f"The screen: {picture}")


def play(name: str, scene: Callable, guest: Guest, folder: Path, *more: object) -> None:
    try:
        scene(guest, Person(guest, folder), *more)
    except Exception as error:
        report(guest, folder, FAILED)
        sys.exit(f"ERROR: {name}: {error!r}")
    finally:
        guest.stop()


def run(*parts: str) -> None:
    """Plays all scenes, or those with one of these parts in their name."""
    scenes = [scene for scene in SCENES if not parts or any(part in scene[0] for part in parts)]
    if not scenes:
        sys.exit("No scene has such a name.")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        folder = Path(tmp)
        for name, scene, chain, devices in scenes:
            model = None
            if chain:
                model = folder / "chain.gguf"
                write_gguf(model, **chain)
            build_system(folder / "stick", model)
            saved = folder / "stick" / "EVOLOS" / "SAVED"
            shutil.rmtree(saved, ignore_errors=True)
            memory = 1024
            if isinstance(scene, tuple) and start_chosen_model in scene:
                memory = MEMORY_TO_CHOOSE
                write_gguf(folder / CHOSEN, REMOTE_LIST)
                choose_model(saved, folder / CHOSEN)
            keys = folder / "stick" / "EVOLOS" / "keys.kdbx"
            keys.unlink(missing_ok=True)
            if scene is driver_as_program:
                (folder / "stick" / "EVOLOS" / "PS2.ELF").unlink()
            is_first = isinstance(scene, tuple) and ask_for_passphrase in scene
            if is_first or scene in (model_in_the_cloud, install):
                shutil.copyfile(KEYS, keys)
            if isinstance(scene, tuple) and {open_page, allow_scripts} & set(scene):
                trust_test_sites(folder / "stick")
            (folder / "stick" / "EVOLOS" / NEW_FIRMWARE).unlink(missing_ok=True)
            image = folder / "stick.img"
            write_image(folder / "stick", image)
            if callable(devices):
                for part in scene if isinstance(scene, tuple) else (scene,):
                    around = devices()
                    try:
                        guest = Guest(image, folder, devices=around.devices(), keeps=True)
                        play(name, part, guest, folder, around)
                    finally:
                        around.stop()
            elif isinstance(scene, tuple):
                for part in scene:
                    guest = Guest(image, folder, memory, devices=devices, keeps=True)
                    play(name, part, guest, folder, image)
            else:
                play(name, scene, Guest(image, folder, devices=devices), folder)
            print(f"OK: {name}.", flush=True)


if __name__ == "__main__":
    run(*sys.argv[1:])
