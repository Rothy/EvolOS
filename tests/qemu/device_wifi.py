"""Two devices with the same tag move to another Wi-Fi over the network, one after the other,
after a person agreed to their names. See docs/adr/0077-another-wi-fi-for-a-group.md

The keys are also in views/chat/src/devices/wifi/steps_tests.rs, which needs no QEMU."""

from __future__ import annotations

import time
from functools import partial
from typing import TYPE_CHECKING

from arriving import NAME, NEW_PASSWORD, PASSPHRASE, PASSWORD, has_button, rest, tells_no_secret
from build import ROOT
from devices import accept_functions, close_page, open_page, start_paired
from fake_device import SECOND_ADDRESS, THIRD_ADDRESS, FakeDevice
from fake_network import FakeNetwork
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# EvolOS waits for each device to come back, and looks for it again and again.
MOVE_TIMEOUT = 240
# Where all devices are at first. The file of keys does not have it.
HOME = ("Meadow", "fivebluetrains")
NEW = (NAME, PASSWORD)
# Somebody has changed the password at the router.
CHANGED = (NAME, NEW_PASSWORD)
ROOM = "Room: Garage"
RIGHTS = "observe,control,develop"
FIRST_FAILED = "[devices] moving devices: the first one did not get there"
ALL_HAD_THEIR_TURN = "[devices] moving devices: each one had its turn"
# Seconds in which a move would have begun by itself.
QUIET = 45
# The page has the button for the next step within this: so far from the middle.
PAGE = (700, 460)
# In the list, behind the field for the search.
TO_WIFI = [
    "All", "Needs you", "Connected", "Not reached", "Everything", "Computers", "Microcontrollers",
    "Folders", "Tags", "Add tags", "Wi-Fi",
]  # fmt: skip
# On the page, once the garage has a Wi-Fi of its own.
TO_MOVE = ["All devices", "Choose a Wi-Fi", "Show", "Move them"]
# Backwards from the button that opened the last dialog.
TO_TYPE_AGAIN = ["Remove", "Change", "Move them", "Type the password again"]


def around(count: int, *wifis: tuple[str, str]) -> FakeNetwork:
    """So many devices are at home, and these networks are around them as well."""
    addresses: list[dict] = [{}, {"address": SECOND_ADDRESS}, {"address": THIRD_ADDRESS}]
    devices = [FakeDevice(**address) for address in addresses[:count]]
    for device in devices:
        device.live_in(HOME, *wifis)
    names = ("device", "second_device", "third_device")
    return FakeNetwork("e1000e", **dict(zip(names, devices)))


def three_devices() -> FakeNetwork:
    return around(3, NEW)


def wrong_password() -> FakeNetwork:
    return around(2, CHANGED)


def two_devices() -> FakeNetwork:
    return around(2, NEW)


def move_group(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, partial(see_group_move, network=network), has_keys=True)


def stop_after_first(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, partial(see_first_fail, network=network), has_keys=True)


def cut_power_while_moving(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, partial(see_no_move, network=network), has_keys=True)


def see_group_move(
    guest: Guest, person: Person, _: FakeDevice, own: str, network: FakeNetwork
) -> None:
    *garage, cellar = network.all_devices
    meet_devices(guest, person, own, network)
    turn = cellar.turn()
    log = agree_for_garage(guest, person, garage)
    for done in (1, 2):
        guest.expect(f"[devices] moving devices: {done} of 2", MOVE_TIMEOUT, log)
    guest.expect(ALL_HAD_THEIR_TURN, REPLY_TIMEOUT, log)
    assert [device.login() for device in garage] == [" ".join(NEW)] * 2
    assert (cellar.login(), cellar.turn()) == (" ".join(HOME), turn), "it is in no group"
    person.look()
    save(guest, "all-there")
    close_page(person)
    tells_nothing(guest)
    person.shut_down()


def see_first_fail(
    guest: Guest, person: Person, _: FakeDevice, own: str, network: FakeNetwork
) -> None:
    garage = network.all_devices
    meet_devices(guest, person, own, network)
    turns = [device.turn() for device in garage]
    log = agree_for_garage(guest, person, garage)
    log = guest.expect(FIRST_FAILED, MOVE_TIMEOUT, log)
    asked = [device.turn() != turn for device, turn in zip(garage, turns)]
    assert sorted(asked) == [False, True], "only one was told"
    assert [device.login() for device in garage] == [" ".join(HOME)] * 2, "it went back"
    rest(person)
    save(guest, "first-failed")

    # The page says how to go on.
    for _ in TO_TYPE_AGAIN:
        person.press("shift-tab")
    person.press("ret")
    rest(person)
    save(guest, "type-again")
    person.type(NEW_PASSWORD)
    person.press("ret")
    rest(person)
    agree(person)
    guest.expect("[devices] moving devices: 2 of 2", 2 * MOVE_TIMEOUT, log)
    assert [device.login() for device in garage] == [" ".join(CHANGED)] * 2
    person.look()
    tells_nothing(guest)
    close_page(person)
    person.shut_down()


def see_no_move(
    guest: Guest, person: Person, _: FakeDevice, own: str, network: FakeNetwork
) -> None:
    """The one that was told gets there by itself. The other one waits for a person."""
    garage = network.all_devices
    meet_devices(guest, person, own, network)
    for device in garage:
        device.hold_radio(True)
    turns = [device.turn() for device in garage]
    log = agree_for_garage(guest, person, garage)

    def told() -> list[bool]:
        return [device.turn() != turn for device, turn in zip(garage, turns)]

    person.wait("that a device tries", lambda _: any(told()))
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT, log)
    tells_nothing(guest)
    guest.cut_power(has_stick=True)
    # EvolOS visits both before anybody opens the keys, and the lines stay open.
    visits = [device.visits for device in garage]
    assert sorted(told()) == [False, True]
    first, other = garage if told()[0] else reversed(garage)
    for device in garage:
        device.hold_radio(False)

    log = open_keys(guest, person)
    person.wait(
        "a visit to both",
        lambda _: all(device.visits > before for device, before in zip(garage, visits)),
    )
    time.sleep(QUIET)
    assert (first.login(), other.login()) == (" ".join(NEW), " ".join(HOME))
    assert sum(told()) == 1, "nobody has agreed since the start"
    assert "moving devices" not in guest.output[log:]

    before = person.look()
    person.ask("show devices")
    person.wait("the devices", lambda now: now != before)
    person.look()
    person.press("tab")
    open_wifi(person)
    person.wait("the button that moves the other one", lambda now: has_button(now, PAGE))
    save(guest, "after-power-cut")
    for _ in TO_MOVE:
        person.press("tab")
    person.press("ret")
    rest(person)
    agree(person)
    guest.expect(ALL_HAD_THEIR_TURN, MOVE_TIMEOUT, log)
    assert other.login() == " ".join(NEW)
    person.look()
    tells_nothing(guest)
    close_page(person)
    person.shut_down()


def meet_devices(guest: Guest, person: Person, own: str, network: FakeNetwork) -> None:
    """Two of them are in the garage."""
    guest.expect(f"[devices] found {len(network.all_devices)} devices", BOOT_TIMEOUT)
    open_keys(guest, person)
    for device in network.all_devices:
        device.own(own, RIGHTS)
        person.wait("a visit", lambda _, device=device: device.visits > 0)
    for part in ("balc", "hall"):
        open_page(person, part)
        accept_functions(person)
        for _ in ["All devices", "Tags"]:
            person.press("tab")
        person.press("ret")
        person.type(ROOM)
        log = len(guest.output)
        person.press("ret")
        guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT, log)
        person.look()
        close_page(person)


def open_keys(guest: Guest, person: Person) -> int:
    """At the start. Returns where the log is then."""
    log = guest.expect("[keys] the keys are Locked", BOOT_TIMEOUT)
    person.wait("the question for the passphrase", lambda now: now.shows_lock())
    person.type(PASSPHRASE)
    person.press("ret")
    log = guest.expect("[keys] the keys are Open", REPLY_TIMEOUT, log)
    person.wait_for_chat()
    return log


def open_wifi(person: Person) -> None:
    """From the field for the search in the list."""
    for _ in TO_WIFI:
        person.press("tab")
    person.press("ret")
    person.look()


def agree_for_garage(guest: Guest, person: Person, garage: list[FakeDevice]) -> int:
    """The garage gets the only Wi-Fi in the file of keys. Returns where the log is then."""
    before = person.look()
    person.ask("show devices")
    person.wait("the devices", lambda now: now != before)
    person.look()
    person.press("tab")
    for _ in "hall":
        person.guest.key("backspace")
    person.look()
    open_wifi(person)
    save(guest, "no-rule")
    for _ in ["All devices", "Choose a Wi-Fi", "Another Wi-Fi for a group"]:
        person.press("tab")
    person.press("ret")
    rest(person)
    for _ in range(2):  # First the only group, and then the only Wi-Fi.
        person.press("tab")
        person.press("ret")
        rest(person)
    save(guest, "names")
    assert [device.login() for device in garage] == [" ".join(HOME)] * len(garage)
    log = len(guest.output)
    agree(person)
    guest.expect("[devices] moving devices: 0 of 2", REPLY_TIMEOUT, log)
    return log


def agree(person: Person) -> None:
    """In a dialog that a person has read. Behind "Cancel" is the button that agrees."""
    assert has_button(person.look())
    person.press("tab")
    person.press("ret")


def tells_nothing(guest: Guest) -> None:
    tells_no_secret(guest, *HOME)


def save(guest: Guest, name: str) -> None:
    guest.screenshot(ROOT / "target" / f"device-wifi-{name}.png")


# What each scene does, and what is around it. All of them need `arriving.KEYS`.
SCENES = [
    ("moves two devices of a group to another Wi-Fi, and no other one", move_group, three_devices),
    (
        "tells no second device to move after the first one failed, and types the password again",
        stop_after_first,
        wrong_password,
    ),
    (
        "moves no device by itself after a power cut in the middle of a move",
        cut_power_while_moving,
        two_devices,
    ),
]
