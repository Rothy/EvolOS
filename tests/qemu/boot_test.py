"""Boots EvolOS in QEMU from a virtual USB stick and uses it like a person:
with a keyboard, a mouse and a look at the screen."""

import shutil
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

from build import build_system  # noqa: E402
from chain_model import write_gguf  # noqa: E402
from fat32 import write_image  # noqa: E402
from model import convert  # noqa: E402
from qemu import Guest, key_name  # noqa: E402

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
FAILED = ROOT / "target" / "boot-test-failed.png"

HEADER = 56
COLUMN = 760
COMPOSER = 86
QUESTION = (440, 190)
# Colors in cells/chat/src/view.rs.
TEXT = b"\xe9\xf1\xec"
AMBER = b"\xf2\xc1\x4e"
PINK = b"\xf2\x87\x9b"
RAISED = b"\x18\x30\x2d"

LIST = ["- one", "\n- two", "\n- three"]
ENDLESS = ["Again", " and again,", " and on,"]

CELLS = ["display", "ps2", "usb", "chat", "model"]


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

    def shows_question(self) -> bool:
        """Looks for the button that switches the PC off."""
        left = (self.width - QUESTION[0]) // 2
        bottom = (self.height + QUESTION[1]) // 2
        return self.color(left + 30, bottom - 42) == PINK

    def header(self) -> bytes:
        return self.pixels[: HEADER * self.width * 3]

    def body(self) -> bytes:
        return self.pixels[HEADER * self.width * 3 :]

    def shows_cells(self) -> bool:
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
        before = self.glance()
        for _ in range(100):
            now = self.glance()
            if now == before:
                return now
            before = now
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
        self.wait("the cells", Picture.shows_cells)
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
    for _ in ["model", "Restart", "Crash it"]:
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
    guest.key("shift-tab")
    guest.key("ret")
    guest.expect("start model", REPLY_TIMEOUT, ready)
    ready = guest.expect("model ready", BOOT_TIMEOUT, ready)
    lines = person.wait("a notice", lambda now: now.notices() > 0).answer_lines()
    person.ask("Once more")
    person.wait("another answer", lambda now: now.answer_lines() > lines)


SCENES = [
    ("starts, types and shuts down without a model", without_model, None, ()),
    (
        "answers, and goes on after crashes of the USB driver and the chat",
        talking,
        {"answer": LIST},
        ("-device", "usb-kbd", "-device", "usb-mouse"),
    ),
    (
        "goes on after a crash of the model in the middle of an answer",
        crash_while_answering,
        {"answer": ENDLESS, "endless": True, "effort": 1 << 15},
        (),
    ),
]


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
            image = folder / "stick.img"
            write_image(folder / "stick", image)
            guest = Guest(image, folder, devices=devices)
            person = Person(guest, folder)
            try:
                scene(guest, person)
            except Exception as error:
                print(guest.output[-6000:])
                if guest.process.poll() is None:
                    guest.screenshot(folder / FAILED.name)
                    shutil.copyfile(folder / FAILED.name, FAILED)
                    print(f"The screen: {FAILED}")
                sys.exit(f"ERROR: {name}: {error!r}")
            finally:
                guest.stop()
            print(f"OK: {name}.", flush=True)


if __name__ == "__main__":
    run()
