"""A person lets one device use the light of another one, and ends it again while
the other one is away."""

from __future__ import annotations

from functools import partial
from typing import TYPE_CHECKING

from devices import NAMES, accept_functions, close_page, open_page, start_paired
from fake_device import LIGHT, FakeDevice
from fake_network import FakeNetwork
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# The other device has a light with the same name itself.
ITS_NAME = f"{NAMES[0]} {LIGHT}"


def introduce_devices(guest: Guest, person: Person, network: FakeNetwork) -> None:
    _, hall = network.all_devices
    start_paired(guest, person, network, partial(use_light_of_other, hall=hall))


def use_light_of_other(
    guest: Guest, person: Person, balcony: FakeDevice, own: str, hall: FakeDevice
) -> None:
    guest.expect("[devices] found 2 devices", BOOT_TIMEOUT)
    person.wait("the chat", lambda now: not now.shows_setup())
    both = (balcony, hall)
    for device in both:
        device.own(own, "observe,control,develop")
        person.wait("a visit", lambda _: device.visits > 0)
    allow_setup(person, "balc")
    close_page(person)
    allow_setup(person, "hall")

    for _ in ["Control", "Observe", "Use something of another device"]:
        person.press("shift-tab")
    person.press("ret")
    person.look()
    for _ in ["Balcony", LIGHT]:
        person.press("shift-tab")
        person.press("ret")
        person.look()
    for _ in ["Back", "Allow this"]:
        person.press("tab")
    assert (hall.targets(), balcony.permits()) == ("", ""), "nobody agreed yet"
    log = len(guest.output)
    person.press("ret")
    guest.expect("[devices] introduction: Known", REPLY_TIMEOUT, log)
    assert hall.targets() == f"{balcony.key} {balcony.address} {LIGHT} as {ITS_NAME}"
    assert balcony.permits() == f"{hall.key} {LIGHT}"
    assert (balcony.targets(), hall.permits()) == ("", ""), "only in one direction"
    person.look()

    assert not hall.call(both), "nothing happens without a rule"
    hall.add_rule(ITS_NAME)
    assert hall.call(both) and balcony.light_is_on() and not hall.light_is_on()

    balcony.is_on = False
    for _ in ["All devices", "Tags", "parts", LIGHT, "Add a connection", "End"]:
        person.press("tab")
    person.press("ret")
    person.look()
    person.press("tab")
    log = len(guest.output)
    person.press("ret")
    guest.expect("introduction: Ending { asks: false, acts: true }", REPLY_TIMEOUT, log)
    assert hall.targets() == "" and not hall.call(both), "its rule is gone too"
    assert balcony.permits() == f"{hall.key} {LIGHT}", "it has not heard of it"
    person.look()
    assert "an introduction ended" not in guest.output

    balcony.is_on = True
    guest.expect("[devices] an introduction ended", 2 * REPLY_TIMEOUT, log)
    assert balcony.permits() == "" and balcony.light_is_on(), "the light stays as it is"
    person.look()
    close_page(person)
    person.shut_down()


def allow_setup(person: Person, part: str) -> None:
    """Its functions are fine too. The page stays open."""
    open_page(person, part)
    accept_functions(person)
    for _ in ["All devices", "Tags", "parts", LIGHT, "Observe", "Control", "Change the setup"]:
        person.press("tab")
    person.press("ret")
    person.look()
