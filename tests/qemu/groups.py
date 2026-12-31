"""A person makes a group of a window and a light. EvolOS tells them that the window is
open, and one yes is enough for the switch of the group. A minute of Automation has only
a few seconds here."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from automation import SAVED, TOO_EARLY, allow_control, leave_things, show_things
from devices import start_paired
from fake_device import LIGHT, FakeDevice
from fake_network import FakeNetwork
from qemu import Guest
from sensors import ALERT_TIMEOUT

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60


def use_group(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, make_group)


def make_group(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    guest.expect("[automate] things: 0, ready", BOOT_TIMEOUT)
    allow_control(person, device, own, ("parts", LIGHT, "window"))
    guest.expect("[automate] things: 2, ready", REPLY_TIMEOUT)
    show_things(person)
    for _ in ["Search", LIGHT, "New group"]:
        person.press("tab")
    person.press("ret")
    person.look()
    for _ in ["Name of the group", "Cancel", "All of Balcony", LIGHT]:
        person.press("tab")
    person.press("ret")
    person.press("tab")  # window
    person.press("ret")
    person.look()
    for _ in [LIGHT, "All of Balcony", "Cancel", "Save"]:
        person.press("shift-tab")
    log = len(guest.output)
    person.press("ret")
    guest.expect(SAVED, REPLY_TIMEOUT, log)
    guest.expect("[automate] groups: 1", REPLY_TIMEOUT, log)
    person.look()

    log = len(guest.output)
    person.press("tab")  # After 15 minutes open
    person.press("ret")
    guest.expect(SAVED, REPLY_TIMEOUT, log)
    closed, log = person.look(), len(guest.output)
    device.move_window(is_open=True)
    person.wait("that the window is open", lambda now: now != closed)
    before = person.look()
    guest.expect("[automate] groups that need a person: 1", ALERT_TIMEOUT, log)
    person.wait("the alert", lambda now: now != before)
    person.look()
    device.move_window(is_open=False)
    guest.expect("[automate] groups that need a person: 0", REPLY_TIMEOUT, log)
    person.wait("the list as before", lambda now: now == closed)

    # The focus is behind the switch of the group. One yes is enough for all of it.
    off, log = person.look(), len(guest.output)
    person.press("shift-tab")
    person.press("ret")
    person.look()
    time.sleep(TOO_EARLY)
    assert not device.light_is_on() and "gets a question" not in guest.output[log:], "nobody agreed yet"
    person.press("right")
    person.press("ret")
    guest.expect("[automate] measured on", REPLY_TIMEOUT, log)
    assert guest.output[log:].count("[devices] automation: the chat gets a question") == 1
    assert device.light_is_on()
    assert person.look() != off, "the group says that it is on"

    log = len(guest.output)
    leave_things(person)
    person.open_cells()
    person.restart_cell("automate")
    guest.expect("[automate] groups: 1", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_panel())
    show_things(person)
    device.move_window(is_open=True)
    guest.expect("[automate] groups that need a person: 1", ALERT_TIMEOUT, log)
    person.look()
    leave_things(person)
    person.shut_down()
