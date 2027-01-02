"""EvolOS leads a person through an old device: it makes a helper from a new board
and measures with it, and it sees what the old device says at USB."""

from __future__ import annotations

import json
import struct
import time
import zlib
from pathlib import Path
from typing import TYPE_CHECKING

from arriving import has_button
from devices import BOOT_TIMEOUT, FAILED, REPLY_TIMEOUT
from fake_network import FakeNetwork
from fat32 import read_saved, write_image
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

# As in sdk/saved.
MAGIC = b"EvolOS saved 1\n\0"
HEAD, BLOCK = 48, 512
HALF_OF_SETTINGS = 512 << 10
NEW_BOARD = "ESP32C3.EFW"
MEASURING_PIN = 3
# 3.3 V, as the two resistors divide them.
MILLIVOLTS = 595
# The AI has asked for this. Nobody here can pretend to be Claude, so it is what
# EvolOS keeps when the PC is turned off.
ANALYSIS = {
    "wish": "my old gateway",
    "name": "Old gateway",
    "stays_closed": False,
    "step": "Measure",
    "said": "You are close. Now we find out where it talks.",
    "task": "Hold the black wire to the metal of the network socket. Touch the third contact with the other one.",
    "findings": [{"text": "The main chip", "is_confirmed": True}],
    "ways": [],
    "notes": "",
    "history": [],
}
AT_USB = ANALYSIS | {
    "step": "Usb",
    "said": "It has a socket for USB. Maybe it tells us more there.",
    "task": "Connect the small socket on the back to this PC with a USB cable.",
}
# After a start, the page waits for 6 seconds without news from the PC.
SETTLES = 8
# From the middle of the screen. The buttons of the page are at its bottom.
PAGE = (380, 500)


def make_helper(guest: Guest, person: Person, network: FakeNetwork) -> None:
    device = network.device
    folder = person.shot.parent
    (folder / "stick" / "EVOLOS" / NEW_BOARD).write_bytes(device.make_bare())
    guest.expect("[devices] found 0 devices", BOOT_TIMEOUT)
    person.finish_setup()
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT)
    person.shut_down()
    guest.stop()

    image, saved = folder / "stick.img", folder / "kept" / "SAVED"
    assert read_saved(image, saved)
    own = choose_model(saved)
    for analysis, go_on in ((ANALYSIS, measure), (AT_USB, connect)):
        begin_in_the_middle(saved, own, analysis)
        write_image(folder / "stick", image, saved)
        guest = Guest(image, folder, devices=network.devices(), keeps=True)
        try:
            go_on(guest, type(person)(guest, folder), device)
        except Exception:
            print(guest.output[-6000:])
            if guest.is_running():
                guest.screenshot(FAILED)
            raise
        finally:
            guest.stop()


def measure(guest: Guest, person: Person, device) -> None:
    log = guest.expect("waits for a person", BOOT_TIMEOUT)
    person.wait_for_chat()
    chat = person.look()
    person.ask("upcycle")
    person.wait("the old device", lambda now: now != chat)
    person.look()
    press_first(person)  # Look at it
    log = guest.expect("a chip for EvolOS Embedded: ESP32-C3", REPLY_TIMEOUT, log)
    person.look()
    save(guest, "make-helper")
    assert "board: " not in guest.output[log:], "nobody agreed yet"
    press_first(person)  # Make it my helper
    log = guest.expect("board: Writing { percent: 50 }", REPLY_TIMEOUT, log)
    log = guest.expect("board: Done", REPLY_TIMEOUT, log)
    log = guest.expect(": EvolOS Embedded", REPLY_TIMEOUT, log)
    guest.expect("helper: Voltage", REPLY_TIMEOUT, log)
    before = person.look()
    device.apply(MEASURING_PIN, MILLIVOLTS)
    person.wait("the voltage", lambda now: now != before)
    measured = person.look()
    save(guest, "measure")
    guest.key("esc")
    guest.expect("helper: stopped", REPLY_TIMEOUT, log)
    person.wait("the chat", lambda now: now != measured)
    person.shut_down()


def connect(guest: Guest, person: Person, _device) -> None:
    """The helper is there from the start, so it is nothing new."""
    guest.expect("waits for a person", BOOT_TIMEOUT)
    person.wait_for_chat()
    chat = person.look()
    person.ask("upcycle")
    person.wait("the old device", lambda now: now != chat)
    wait_for_devices_of_pc(person)
    assert not has_button(person.look(), PAGE), "nothing has appeared yet"
    log = len(guest.output)
    guest.do("device_add usb-mouse,id=old")
    seen = person.wait("what appeared", lambda now: has_button(now, PAGE))
    person.look()
    save(guest, "usb")
    assert "[analysis] Thinking" not in guest.output[log:], "nobody agreed yet"
    press_first(person)  # Show it to the AI
    log = guest.expect("[analysis] Thinking", REPLY_TIMEOUT, log)
    # Its key is not there, so nobody answers.
    guest.expect("[analysis] Failed", REPLY_TIMEOUT, log)
    person.wait("the next page", lambda now: now != seen)
    failed = person.look()
    guest.key("esc")
    person.wait("the chat", lambda now: now != failed)
    person.shut_down()


def wait_for_devices_of_pc(person: Person) -> None:
    """The page asks for it, and changes when it is over. Nothing of the PC may appear
    as new meanwhile, also if the person is faster than its devices."""
    last, since = person.glance(), time.monotonic()
    deadline = since + REPLY_TIMEOUT
    while time.monotonic() - since < SETTLES:
        assert time.monotonic() < deadline, "the page never rests"
        now = person.glance()
        assert not has_button(now, PAGE), "nothing has appeared yet"
        if now != last:
            last, since = now, time.monotonic()


def press_first(person: Person) -> None:
    """The first button is the one that EvolOS recommends."""
    person.press("tab")
    person.press("ret")


def save(guest: Guest, name: str) -> None:
    guest.screenshot(FAILED.with_name(f"helper-{name}.png"))


def choose_model(saved: Path) -> bytes:
    """Returns the number of the stick, which each record carries."""
    settings = saved / "SETTINGS.DAT"
    data = bytearray(settings.read_bytes())
    halves = [read_record(data[start:]) for start in (0, HALF_OF_SETTINGS)]
    own, counter, text = max((one for one in halves if one), key=lambda one: one[1])
    # Only a model that can see leads through this. It is never asked here.
    text += b"model.1 claude claude-sonnet-5-6\n"
    put(data, 0, record(own, counter + 1, text))
    settings.write_bytes(data)
    return own


def begin_in_the_middle(saved: Path, own: bytes, analysis: dict[str, object]) -> None:
    views = saved / "VIEWS.DAT"
    data = bytearray(views.read_bytes())
    put(data, 0, record(own, 1, b"evolos analysis 1\n\n" + json.dumps(analysis).encode()))
    views.write_bytes(data)


def put(data: bytearray, start: int, new: bytes) -> None:
    data[start : start + len(new)] = new


def read_record(data: bytes) -> tuple[bytes, int, bytes] | None:
    counter, length, _ = struct.unpack("<QII", data[32:HEAD])
    if data[:16] != MAGIC:
        return None
    return bytes(data[16:32]), counter, bytes(data[HEAD : HEAD + length])


def record(own: bytes, counter: int, content: bytes) -> bytes:
    head = MAGIC + own + struct.pack("<QI", counter, len(content))
    whole = head + struct.pack("<I", zlib.crc32(content, zlib.crc32(head))) + content
    return whole.ljust(-(-len(whole) // BLOCK) * BLOCK, b"\0")
