"""A person says what a thermometer is for, and hears of it before the freezer
thaws. A minute of Automation has only a few seconds here."""

from __future__ import annotations

import shutil
from pathlib import Path
from typing import TYPE_CHECKING

from automation import SAVED, leave_things, show_things
from build import CELL_TARGET, ROOT, compile_package
from devices import accept_functions, close_page, open_page, start_paired
from fake_device import FakeDevice
from fake_network import FakeNetwork
from qemu import Guest
from tasks import show_tasks
from versions import TEST_MINUTE

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# Long enough for the values, which come about every 30 seconds.
SECONDS_OF_A_MINUTE = 3
# 20 of these minutes, two more values, and the pace of a slow guest.
ALERT_TIMEOUT = 240
COLD, IN_THE_HAND, WARM = -18.0, -15.0, -5.0


def shorten_minutes(stick: Path) -> None:
    folder = ROOT / "target" / "short-minutes"
    short = {TEST_MINUTE: str(SECONDS_OF_A_MINUTE)}
    built = compile_package("evolos-automate", CELL_TARGET, folder, for_test=short)
    shutil.copyfile(built / "automate", stick / "EVOLOS" / "AUTOMATE.ELF")


def watch_freezer(guest: Guest, person: Person, network: FakeNetwork) -> None:
    network.device.set_temperature(COLD)
    start_paired(guest, person, network, say_what_it_is_for)


def say_what_it_is_for(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    guest.expect("[automate] things: 0, ready", BOOT_TIMEOUT)
    person.wait_for_chat()
    device.own(own, "observe")
    person.wait("a visit", lambda _: device.visits > 0)
    open_page(person, "balc")
    accept_functions(person)
    close_page(person)
    guest.expect("[automate] sensors: 3", REPLY_TIMEOUT)

    show_things(person)
    for _ in ["Search", "Freezer"]:
        person.press("tab")
    asked, log = person.look(), len(guest.output)
    person.press("ret")
    guest.expect(SAVED, REPLY_TIMEOUT, log)
    guest.expect("[automate] watches sensors: 1", REPLY_TIMEOUT, log)
    held = person.look()
    assert held != asked, "the card says what EvolOS does now"
    device.set_temperature(IN_THE_HAND)
    person.wait("that the sensor works", lambda now: now != held)
    person.look()
    leave_things(person)
    chat = person.look()

    log = len(guest.output)
    device.set_temperature(WARM)
    guest.expect("[automate] sensors that need a person: 1", ALERT_TIMEOUT, log)
    guest.expect("[tasks] tasks: 1, open: 1", REPLY_TIMEOUT, log)
    person.wait("the alert above the chat", lambda now: now != chat)
    person.look()
    show_tasks(person)
    person.press("esc")

    # Without a proof that it is cold again, the task stays.
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("automate")
    guest.expect("[automate] knows what was wanted: 0, and sensors: 1", REPLY_TIMEOUT, log)
    guest.expect("[automate] sensors that need a person: 1", ALERT_TIMEOUT, log)
    assert "[tasks] tasks: 1, open: 0" not in guest.output[log:]
    device.set_temperature(COLD)
    guest.expect("[automate] sensors that need a person: 0", ALERT_TIMEOUT, log)
    guest.expect("[tasks] tasks: 1, open: 0", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_panel())
    # Nobody has seen the alert, and the food looks as before.
    assert person.look() != chat, "it was too warm"
    person.press("shift-tab")  # Got it, the last button
    person.press("ret")
    person.wait("the chat without the alert", lambda now: now == chat)
    person.shut_down()
