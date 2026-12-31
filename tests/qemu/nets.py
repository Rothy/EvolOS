"""A second net takes in each device with a tag. A device gets this tag later and comes in by
itself, so an automation in this net can switch its light. The net goes away with it."""

from __future__ import annotations

from functools import partial
from typing import TYPE_CHECKING

from automation import SAVED, allow_control, say_harmless
from build import ROOT
from devices import close_page, open_page, start_paired
from fake_device import LIGHT, SECOND_ADDRESS, FakeDevice
from fake_network import FakeNetwork
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# Not a room, because Automation could learn that from the light alone.
TAG = "Floor: Cellar"
SENTENCE = f"turn the {LIGHT} on at 22:00"


# On the page with the devices of a net, behind its name.
TO_REMOVE = [
    "Everything", "What has a tag", "Only what I choose", TAG, "Balcony", "Hall", "Save", "Cancel",
    "Remove net",
]  # fmt: skip


def two_devices() -> FakeNetwork:
    second = FakeDevice(address=SECOND_ADDRESS)
    return FakeNetwork(device=FakeDevice(parts="window"), second_device=second)


def come_in_by_tag(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, partial(make_net, network=network))


def make_net(
    guest: Guest, person: Person, device: FakeDevice, own: str, network: FakeNetwork
) -> None:
    guest.expect("[automate] things: 0, ready", BOOT_TIMEOUT)
    allow_control(person, device, own, ("parts", LIGHT, "window"))
    guest.expect("[automate] things: 2, ready", REPLY_TIMEOUT)
    say_harmless(person, ("parts", "window"))
    other = network.all_devices[1]
    other.own(own, "observe,control")
    person.wait("a visit", lambda _: other.visits > 0)
    # Nobody accepts its functions, so there is only one light.
    add_tag(guest, person, "hall", ["All devices", "Use these functions", "Tags"])

    show_net(person)
    person.press("tab")  # Plus
    person.press("ret")
    person.look()
    for _ in ["Everything", "What has a tag"]:
        person.press("tab")
    person.press("ret")
    for _ in ["Only what I choose", TAG]:
        person.press("tab")
    person.press("ret")
    save_picture(person, "new")
    for _ in ["Balcony", "Hall", "Save"]:
        person.press("tab")
    log = len(guest.output)
    person.press("ret")
    guest.expect(SAVED, REPLY_TIMEOUT, log)
    guest.expect("[automate] nets: 2, plans: 0", REPLY_TIMEOUT, log)
    empty = save_picture(person, "empty")
    person.press("esc")

    # The light is not in this net yet. Then its device gets the tag, and nobody opens the net.
    add_tag(guest, person, "balc", ["All devices", "Tags"])
    show_net(person)
    assert save_picture(person, "with-light") != empty
    person.ask(SENTENCE)
    save_picture(person, "proposal")
    log = len(guest.output)
    person.press("tab")
    person.press("ret")
    guest.expect("[automate] nets: 2, plans: 1", REPLY_TIMEOUT, log)
    save_picture(person, "saved")
    person.press("esc")

    # It is in this net and not in the first one, so it goes with it.
    show_net(person)
    for _ in ["Close", "Devices in this net"]:
        person.press("shift-tab")
    person.press("ret")
    save_picture(person, "devices")
    for _ in TO_REMOVE:
        person.press("tab")
    person.press("ret")
    save_picture(person, "remove")
    person.press("tab")  # Behind the button that keeps it.
    log = len(guest.output)
    person.press("ret")
    guest.expect("[automate] nets: 1, plans: 0", REPLY_TIMEOUT, log)
    save_picture(person, "removed")
    person.press("esc")
    person.shut_down()


def show_net(person: Person) -> None:
    chat = person.look()
    person.ask("show automation")
    person.wait("the net", lambda now: now != chat)
    person.look()


def add_tag(guest: Guest, person: Person, part: str, way: list[str]) -> None:
    open_page(person, part)
    for _ in way:
        person.press("tab")
    person.press("ret")
    person.type(TAG)
    log = len(guest.output)
    person.press("ret")
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT, log)
    person.look()
    close_page(person)


def save_picture(person: Person, name: str):
    picture = person.look()
    person.guest.screenshot(ROOT / "target" / f"nets-{name}.png")
    return picture
