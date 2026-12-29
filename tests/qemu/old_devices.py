"""EvolOS makes a helper from a new board and measures with it, while it leads a
person through an old device."""

from __future__ import annotations

import json
import struct
import zlib
from pathlib import Path
from typing import TYPE_CHECKING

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
    begin_in_the_middle(saved)
    write_image(folder / "stick", image, saved)
    guest = Guest(image, folder, devices=network.devices(), keeps=True)
    try:
        measure(guest, type(person)(guest, folder), device)
    except Exception:
        print(guest.output[-6000:])
        if guest.is_running():
            guest.screenshot(FAILED)
        raise
    finally:
        guest.stop()


def measure(guest: Guest, person: Person, device) -> None:
    log = guest.expect("waits for a person", BOOT_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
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


def press_first(person: Person) -> None:
    """The first button is the one that EvolOS recommends."""
    person.press("tab")
    person.press("ret")


def save(guest: Guest, name: str) -> None:
    guest.screenshot(FAILED.with_name(f"helper-{name}.png"))


def begin_in_the_middle(saved: Path) -> None:
    settings = saved / "SETTINGS.DAT"
    data = bytearray(settings.read_bytes())
    halves = [read_record(data[start:]) for start in (0, HALF_OF_SETTINGS)]
    own, counter, text = max((one for one in halves if one), key=lambda one: one[1])
    # Only a model that can see leads through this. It is never asked here.
    text += b"model.1 claude claude-sonnet-5-6\n"
    put(data, 0, record(own, counter + 1, text))
    settings.write_bytes(data)

    views = saved / "VIEWS.DAT"
    data = bytearray(views.read_bytes())
    put(data, 0, record(own, 1, b"evolos analysis 1\n\n" + json.dumps(ANALYSIS).encode()))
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
