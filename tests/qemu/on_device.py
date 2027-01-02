"""An automation moves to its device. With EvolOS off, the device goes on alone, and when
EvolOS is back, it leaves that to the device."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from automation import allow_control, allow_setup, leave_things, say_harmless, show_things
from build import ROOT
from devices import start_paired
from fake_device import LIGHT, FakeDevice
from fake_network import FakeNetwork
from plans import leave, propose, save
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# A device is read about every ten seconds, and a visit can come in between.
VISIT_TIMEOUT = 90
# The first firmware that counts the time anew when its input goes on again.
FIRMWARE = "0.10.1"
MINUTE = 60
ON_DEVICE = "[automate] plans that devices carry out: 1"


def leave_it_to_device(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, move_to_device)


def move_to_device(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    device.have_firmware(FIRMWARE)
    device.move_window(is_open=True)
    guest.expect("[automate] things: 0, ready", BOOT_TIMEOUT)
    rights = "observe,control,develop"
    allow_control(person, device, own, ("parts", LIGHT, "window"), rights)
    guest.expect("[automate] things: 2, ready", REPLY_TIMEOUT)
    say_harmless(person, ("parts", "window"))
    allow_setup(person, ("parts", "window"))

    log = len(guest.output)
    propose(person, f"When the window closes, turn the {LIGHT} on for 1 minute")
    assert ON_DEVICE not in guest.output[log:], "nobody agreed yet"
    save(guest, person, 1)
    guest.expect(ON_DEVICE, VISIT_TIMEOUT, log)
    person.look()
    guest.screenshot(ROOT / "target" / "on-device.png")
    assert not device.light_is_on()
    leave(person)
    person.shut_down()
    guest.stop()

    close_window(device)
    began = time.monotonic()
    wait_until(began + MINUTE / 2)
    assert device.light_is_on(), "nobody is there, and the device does it alone"
    # Whoever comes by again gets the whole minute again.
    device.move_window(is_open=True)
    assert device.light_is_on()
    time.sleep(1)  # Anything shorter than 50 ms is only a contact that bounces.
    close_window(device)
    wait_until(began + MINUTE + 10)
    assert device.light_is_on(), "the time begins anew"
    wait_until(began + MINUTE * 3 / 2 + 5)
    assert not device.light_is_on()
    device.move_window(is_open=True)
    assert not device.light_is_on()

    visits = device.visits
    guest.cut_power(has_stick=True)
    guest.expect("[automate] nets: 1, plans: 1", BOOT_TIMEOUT)
    guest.expect("[automate] things: 2, ready", BOOT_TIMEOUT)
    person.wait_for_chat()
    person.wait("a visit", lambda _: device.visits > visits)
    show_things(person)
    see_what_device_does(guest, person, device)
    leave_things(person)
    person.shut_down()


def see_what_device_does(guest: Guest, person: Person, device: FakeDevice) -> None:
    """The list of things is open. It follows the light, and EvolOS switches nothing."""
    log = len(guest.output)
    off = person.look()
    close_window(device)
    person.wait("that the window closed", lambda now: now != off)
    closed = person.look()
    device.move_window(is_open=True)
    person.wait("that the window opened", lambda now: now != closed)
    on = person.look()
    guest.screenshot(ROOT / "target" / "on-device-again.png")
    assert device.light_is_on(), "the minute is not over"
    assert on != off, "the window is as before, so the list shows that the light is on"
    person.wait("that the light is off", lambda now: now == off)
    assert not device.light_is_on()
    for word in ("[automate] plan ", "[automate] measured ", "[automate] not switched"):
        assert word not in guest.output[log:], "only the device does it"


def close_window(device: FakeDevice) -> None:
    """The device looks at its contact before each answer."""
    device.move_window(is_open=False)
    assert device.light_is_on()


def wait_until(moment: float) -> None:
    time.sleep(max(0, moment - time.monotonic()))
