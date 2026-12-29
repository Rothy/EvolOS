"""A person runs Automation on a second computer, which switches the light of the
first one, and takes it back when the second one is off. See
docs/adr/0056-automation-beside-devices.md"""

from __future__ import annotations

import time
from functools import partial
from typing import TYPE_CHECKING

from automation import allow_control, choose_switch, press_switch, show_things
from devices import start_paired
from fake_device import ADDRESS, LIGHT, FakeDevice
from fake_network import ARP, IPV4, FakeNetwork
from fat32 import write_image
from frames import packed
from qemu import Guest
from units import let_in, neighbor, start_unit, to_the_chat

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# Seconds after which the last change is on both sticks. EvolOS saves it at most every ten.
ALL_IS_SAVED = 15
# What the first computer says once the second one is gone.
ALONE = "other managers: 1, connected: 0"
USES_OTHER = "[devices] automation: uses the devices of another EvolOS"
IS_USED = "[devices] automation: another EvolOS uses the devices here"
NOT_HERE = "[automate] things: 1, used by another EvolOS"
READY = "[automate] things: 1, ready"
SAVED = "[storage] saved the state of automation"
MOVED = "changing the active manager"
QUESTION = "[devices] automation: the chat gets a question"


def run_automation_apart(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, partial(use_other_devices, network=network))


def use_other_devices(
    guest: Guest, person: Person, device: FakeDevice, own: str, network: FakeNetwork
) -> None:
    guest.expect("[devices] found 1 devices", BOOT_TIMEOUT)
    allow_control(person, device, own)
    guest.expect(READY, REPLY_TIMEOUT)
    folder = person.shot.parent / "second"
    folder.mkdir()
    image = folder / "stick.img"
    write_image(person.shot.parent / "stick", image)

    with neighbor(image, folder, network) as second:
        other = type(person)(second, folder)
        join(person, other)
        move_there(person, other)
        switch_from_there(person, other, device)
        # The second computer loses its power while the card is open.
        press_switch(second, other, device, is_on=True)
        assert MOVED not in second.output, "the devices never moved"
        log = len(guest.output)
    log = guest.expect(ALONE, REPLY_TIMEOUT, log)
    assert device.light_is_on(), "nobody agreed"

    # The devices never need Automation.
    person.ask(f"turn off the {LIGHT}")
    person.look()
    assert device.light_is_on(), "nobody agreed yet"
    person.use_card(1)
    guest.expect("[devices] measured off", REPLY_TIMEOUT, log)
    assert not device.light_is_on()

    with neighbor(image, folder, network) as second:
        second.expect(USES_OTHER, BOOT_TIMEOUT)
        second.expect("[automate] knows what was wanted: 1", REPLY_TIMEOUT)
        second.expect("[automate] something was changed elsewhere", REPLY_TIMEOUT)
        second.expect(READY, REPLY_TIMEOUT)
        type(person)(second, folder).look()
        assert QUESTION not in second.output, "it only compares"
        assert MOVED not in second.output
        assert not device.light_is_on(), "the light stays as the person wanted it last"
        log = len(guest.output)
    guest.expect(ALONE, REPLY_TIMEOUT, log)
    take_back(person, device)

    with neighbor(image, folder, network) as second:
        # It was named still when it lost its power.
        second.expect("[devices] automation: another manager has the devices", BOOT_TIMEOUT)
        second.expect(NOT_HERE, REPLY_TIMEOUT)
        type(person)(second, folder).look()
        assert READY not in second.output and QUESTION not in second.output
        assert MOVED not in second.output
        assert device.light_is_on(), "it switches nothing"
    assert MOVED not in guest.output, "the devices never moved"
    check_packets(network, device)
    person.shut_down()


def join(person: Person, other: Person) -> None:
    """The second one has never been used before."""
    other.guest.expect("[storage] saved the list of devices", BOOT_TIMEOUT)
    other.finish_setup()
    for one in (person, other):
        one.guest.expect("[network] Online", REPLY_TIMEOUT)
        one.look()
    start_unit(person)
    person.press("esc")
    person.look()
    person.ask("show unit")
    let_in(person, other)
    to_the_chat(other)


def move_there(person: Person, other: Person) -> None:
    """The unit is still open on the first computer."""
    guest, second = person.guest, other.guest
    person.look()
    for _ in ["Let another EvolOS join", "Kitchen"]:
        person.press("shift-tab")
    person.press("ret")
    person.look()
    log, there = len(guest.output), len(second.output)
    person.press("shift-tab")  # Run Automation there, the last button
    person.press("ret")
    person.look()
    assert IS_USED not in guest.output, "nobody agreed yet"
    person.press("tab")
    person.press("ret")
    guest.expect(IS_USED, REPLY_TIMEOUT, log)
    guest.expect(NOT_HERE, REPLY_TIMEOUT, log)
    second.expect(USES_OTHER, REPLY_TIMEOUT, there)
    second.expect("[devices] automation: the devices answer", REPLY_TIMEOUT, there)
    second.expect(READY, REPLY_TIMEOUT, there)
    to_the_chat(person)


def switch_from_there(person: Person, other: Person, device: FakeDevice) -> None:
    """The question appears only where the person is, first with a no."""
    guest, second = person.guest, other.guest
    before = person.look()
    show_things(other)
    choose_switch(other)
    log, there = len(guest.output), len(second.output)
    press_switch(second, other, device)
    guest.expect("[devices] automation: the other EvolOS gets a question", REPLY_TIMEOUT, log)
    assert person.look() == before, "nobody is asked here"
    other.press("ret")  # Enter alone says no.
    second.expect("[automate] not switched: Declined", REPLY_TIMEOUT, there)
    other.look()
    assert not device.light_is_on(), "a person said no"

    log, there = len(guest.output), len(second.output)
    press_switch(second, other, device)
    other.press("right")
    other.press("ret")
    second.expect("[automate] measured on", REPLY_TIMEOUT, there)
    assert device.light_is_on()
    time.sleep(ALL_IS_SAVED)
    guest.expect(SAVED, REPLY_TIMEOUT, log)
    second.expect(SAVED, REPLY_TIMEOUT, there)
    assert QUESTION not in guest.output and person.look() == before
    other.look()


def take_back(person: Person, device: FakeDevice) -> None:
    """Nobody has to be asked for that, and the other computer is off."""
    guest = person.guest
    show_things(person)
    log = len(guest.output)
    for _ in ["Search", "Run it here"]:
        person.press("tab")
    person.press("ret")
    guest.expect("[devices] automation: runs here", REPLY_TIMEOUT, log)
    # The light was changed elsewhere, so it can be that nothing is wanted from it now.
    guest.expect("[automate] knows what was wanted: ", REPLY_TIMEOUT, log)
    guest.expect(READY, REPLY_TIMEOUT, log)
    person.look()
    assert not device.light_is_on(), "it only compares"
    choose_switch(person)
    press_switch(guest, person, device)
    log = len(guest.output)
    person.press("right")
    person.press("ret")
    guest.expect("[automate] measured on", REPLY_TIMEOUT, log)
    assert device.light_is_on()
    person.look()
    person.press("esc")
    person.look()


def check_packets(network: FakeNetwork, device: FakeDevice) -> None:
    """The names travel only encrypted, and only one computer talks to the device."""
    sent = b"".join(network.passed + network.neighbor.passed)
    assert b"home" in sent, "the name of the unit is known to all"
    for name in (LIGHT.encode(), b"Balcony", b"kitchen"):
        assert name not in sent, name
    for frame in network.neighbor.passed:
        kind = int.from_bytes(frame[12:14])
        # Where the packet goes, or whom it looks for.
        target = {IPV4: frame[30:34], ARP: frame[38:42]}.get(kind)
        assert target != packed(ADDRESS) and frame[:6] != device.mac, frame.hex()
