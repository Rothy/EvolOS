"""The chat hangs or reads nothing, and EvolOS starts it again, but not for ever."""

from __future__ import annotations

import re
import shutil
from pathlib import Path
from typing import TYPE_CHECKING

from build import compile_cell
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# EvolOS waits for a minute, and the PC of the test may be slow.
HANG_TIMEOUT = 150
# In tests/stuck/src/main.rs, one for each start.
COLORS = (b"\x20\x80\x40", b"\x20\x40\xa0", b"\x90\x30\xa0", b"\xa0\x60\x20")
# The pointer lies in the middle.
PLACE = (480, 270)
SILENT = re.compile(r"\] \[manager\] (?:chat|display) does not answer")


def replace_chat(stick: Path, program: str) -> None:
    shutil.copyfile(compile_cell(program), stick / "EVOLOS" / "CHAT.ELF")


def hanging_chat(guest: Guest, person: Person) -> None:
    """Another program takes the place of the chat. It can only hang."""
    guest.expect("[chat] stuck: works for 20 seconds", BOOT_TIMEOUT)
    log = guest.expect("[chat] stuck: answers after its work", REPLY_TIMEOUT)
    assert not SILENT.search(guest.output), "a chat that works for long does not hang"
    for start, color in enumerate(COLORS, 1):
        person.wait("the picture of this start", lambda now: now.color(*PLACE) == color)
        log = guest.expect("[chat] stuck: hangs from now on", REPLY_TIMEOUT, log)
        if start < len(COLORS):
            log = guest.expect("chat does not answer, so it starts again", HANG_TIMEOUT, log)
    log = guest.expect("so it stays as it is", HANG_TIMEOUT, log)
    # Everything else goes on.
    guest.do("device_add usb-kbd,id=late")
    guest.expect(": keyboard", REPLY_TIMEOUT, log)
    assert guest.is_running()
    assert person.glance().color(*PLACE) == COLORS[-1]
    assert len(re.findall(r"\bstart chat\n", guest.output)) == len(COLORS)
    assert "[manager] display does not answer" not in guest.output


def deaf_chat(guest: Guest, person: Person) -> None:
    """Another program asks for much and never reads the answers. That needs no
    minute, so without a count it would start again and again."""
    log = 0
    for start in range(4):
        log = guest.expect(f"[chat] flood: start {start}\n", BOOT_TIMEOUT, log)
        if start < 3:
            log = guest.expect("chat does not answer, so it starts again", REPLY_TIMEOUT, log)
    log = guest.expect("so it stays as it is", REPLY_TIMEOUT, log)
    log = guest.expect("[chat] flood: reads again", REPLY_TIMEOUT, log)
    log = guest.expect("but missed something, so it starts again", REPLY_TIMEOUT, log)
    log = guest.expect("[chat] flood: start 4\n", REPLY_TIMEOUT, log)
    log = guest.expect("so it stays as it is", REPLY_TIMEOUT, log)
    # Everything else goes on.
    guest.do("device_add usb-kbd,id=late")
    guest.expect(": keyboard", REPLY_TIMEOUT, log)
    assert guest.is_running()
    assert "flood: start 5" not in guest.output
