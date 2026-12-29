"""A PC whose firmware offers no picture, for example because no screen is
connected, runs like any other."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
NO_SCREEN = ("-vga", "none")
# Between two keys, because nobody sees when the chat is ready for the next one.
PAUSE = 0.5


def without_screen(guest: Guest, person: Person) -> None:
    """Nobody sees anything, so the log and the end of the PC have to do."""
    log = guest.expect("no screen, drawing into memory", BOOT_TIMEOUT)
    guest.expect("[display] screen 1920 x 1080", BOOT_TIMEOUT, log)
    guest.expect("[chat] window 1920 x 1080", BOOT_TIMEOUT, log)
    guest.expect("keyboard true", BOOT_TIMEOUT)
    guest.expect("MODEL.GGU is missing", BOOT_TIMEOUT)
    # Long enough for several questions of the manager.
    time.sleep(REPLY_TIMEOUT + 15)
    for key in [*"shut", "spc", *"down", "ret"]:
        guest.key(key)
        time.sleep(PAUSE)
    time.sleep(5)
    guest.key("right")
    time.sleep(5)
    guest.key("ret")
    guest.expect_power_off(REPLY_TIMEOUT)
    assert guest.output.count("start display\n") == guest.output.count("start chat\n") == 1
