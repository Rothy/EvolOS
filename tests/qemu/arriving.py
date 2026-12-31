"""A person plugs in a new device and agrees once. It joins the Wi-Fi from the file with the
keys, and nobody types a password. See docs/adr/0070-keys-at-the-start.md

The keys are also in views/chat/src/arriving/steps_tests.rs, which needs no QEMU."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from build import ROOT
from devices import MIDDLE, TOO_EARLY, wait_for_card
from fake_device import FakeDevice
from fake_network import FakeNetwork
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# The value of a sensor comes about every 30 seconds.
VALUE_TIMEOUT = 90
# Made by tests/keys/make.py. It has one Wi-Fi, and this opens it.
KEYS = ROOT / "tests" / "keys" / "one-wifi.kdbx"
PASSPHRASE = "correct horse"
NAME = "Harbour"
PASSWORD = "sevengreenboats"
# Somebody has changed it at the router.
NEW_PASSWORD = "sevenredboats"
# No log may have one of these.
SECRETS = (NAME, PASSWORD, NEW_PASSWORD, "horse")
FREEZER = -18.0

# Where the button of a card is that agrees: so far from the middle.
HALF = (280, 300)
# The upper left corner of a view: left, top, right and bottom. The list of devices has
# nothing there, but the page of a device and Automation have.
TOP = (430, 20, 700, 56)
# In elements/src/style.rs.
PINK = b"\xf2\x87\x9b"
TEXT = b"\xe9\xf1\xec"
# So many points beside each other, four apart. No letter is as wide.
WIDE = 8


def thermometer(password: str = PASSWORD, **more: bool) -> FakeNetwork:
    device = FakeDevice(has_cable=True, login=(NAME, password), parts="thermometer", **more)
    device.set_temperature(FREEZER)
    return FakeNetwork("e1000e", device=device)


def wrong_password() -> FakeNetwork:
    return thermometer(NEW_PASSWORD)


def beside_a_keyboard() -> FakeNetwork:
    return thermometer(beside_keyboard=True)


def with_an_output() -> FakeNetwork:
    return FakeNetwork("e1000e", device=FakeDevice(has_cable=True, login=(NAME, PASSWORD)))


def join_with_one_yes(guest: Guest, person: Person, network: FakeNetwork) -> None:
    log = plug_in(guest, person)
    save(guest, "offer")
    assert network.device.login() == "none", "nobody has agreed yet"
    agree(person)
    guest.expect("[devices] paired a device", REPLY_TIMEOUT, log)
    assert network.device.login() == f"{NAME} {PASSWORD}"
    say_what_it_is_for(guest, person, log)
    tells_no_secret(guest)


def join_with_closed_keys(guest: Guest, person: Person, network: FakeNetwork) -> None:
    log = plug_in(guest, person, opens_keys=False)
    save(guest, "keys-closed")
    person.type(PASSPHRASE)
    person.press("ret")
    guest.expect("[keys] the keys are Open", REPLY_TIMEOUT, log)
    # The card is another one now, with nothing to type.
    person.wait("the question whether to use it", has_button)
    rest(person)
    agree(person)
    guest.expect("[devices] paired a device", REPLY_TIMEOUT, log)
    assert network.device.login() == f"{NAME} {PASSWORD}"
    say_what_it_is_for(guest, person, log)
    tells_no_secret(guest)


def type_the_new_password(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The file has an old one, which the Wi-Fi refuses."""
    log = plug_in(guest, person)
    agree(person)
    log = guest.expect("[devices] not paired: ", REPLY_TIMEOUT, log)
    assert network.device.login() == "none"
    person.wait("the field for the password", has_button)
    rest(person)
    save(guest, "wrong-password")
    person.type(NEW_PASSWORD)
    person.press("ret")
    guest.expect("[devices] paired a device", REPLY_TIMEOUT, log)
    assert network.device.login() == f"{NAME} {NEW_PASSWORD}"
    say_what_it_is_for(guest, person, log)
    tells_no_secret(guest)


def look_at_an_output_first(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The yes is for the device and its Wi-Fi, not for what it can switch."""
    log = plug_in(guest, person)
    agree(person)
    guest.expect("[devices] paired a device", REPLY_TIMEOUT, log)
    assert network.device.login() == f"{NAME} {PASSWORD}"
    person.wait("the page of the device", has_name_on_top)
    person.wait("a visit over the network", lambda _: network.device.visits > 0)
    waits = person.look()
    save(guest, "output")
    assert "[automate] things: 1," not in guest.output[log:], "nobody has accepted it"
    # The button is only there while the functions wait for a person.
    log = len(guest.output)
    for _ in ["All devices", "Use these functions"]:
        person.press("tab")
    person.press("ret")
    guest.expect("[automate] things: 1, ready", REPLY_TIMEOUT, log)
    assert person.look() != waits
    tells_no_secret(guest)


def use_another_port(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The device could be a keyboard as well, and press "yes" by itself."""
    log = plug_in(guest, person)
    card = person.look()
    save(guest, "beside-a-keyboard")
    assert not has_button(card), "there is nothing to agree to"
    person.press("ret")  # Not now
    person.wait("the list", lambda now: now.color(*MIDDLE) != card.color(*MIDDLE))
    person.look()
    assert "[devices] paired a device" not in guest.output[log:]
    assert network.device.login() == "none"
    tells_no_secret(guest)


def plug_in(guest: Guest, person: Person, opens_keys: bool = True) -> int:
    """The first start of a stick that has keys. The cable is in already, and a person lets
    EvolOS look what is there, because it can only be a bridge from USB to serial. Returns
    where the log is then."""
    log = guest.expect("waits for a person", BOOT_TIMEOUT)
    guest.expect("[keys] the keys are Locked", BOOT_TIMEOUT)
    if opens_keys:
        person.wait("the question for the passphrase", lambda now: now.shows_lock())
        person.type(PASSPHRASE)
        person.press("ret")
        guest.expect("[keys] the keys are Open", REPLY_TIMEOUT)
    else:
        person.continue_without_keys()
    person.finish_setup()
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT)
    chat = person.look()
    person.ask("show devices")
    person.wait("the devices", lambda now: now != chat)
    before = person.look()
    person.press("tab")
    person.press("ret")  # Find out
    guest.expect(": EvolOS Embedded", REPLY_TIMEOUT, log)
    wait_for_card(person, before)
    return log


def rest(person: Person) -> None:
    person.look()
    time.sleep(TOO_EARLY)


def agree(person: Person) -> None:
    assert has_button(person.look())
    person.press("tab")
    person.press("ret")


def say_what_it_is_for(guest: Guest, person: Person, log: int) -> None:
    """The first value leads to the question, with nothing pressed in between."""
    guest.expect("[automate] sensors: 2", VALUE_TIMEOUT, log)
    person.wait("Automation", has_name_on_top)
    person.look()
    save(guest, "what-for")
    log = len(guest.output)
    for _ in ["Search", "Freezer"]:
        person.press("tab")
    person.press("ret")
    guest.expect("[automate] watches sensors: 1", REPLY_TIMEOUT, log)
    person.look()


def has_button(picture: Picture, half: tuple[int, int] = HALF) -> bool:
    """Whether the card in the middle has the button that agrees."""
    across, down = half
    row = range(MIDDLE[0] - across, MIDDLE[0] + across, 4)
    for y in range(MIDDLE[1] - down, MIDDLE[1] + down, 4):
        colors = [picture.color(x, y) == PINK for x in row]
        if any(all(colors[at : at + WIDE]) for at in range(len(colors) - WIDE + 1)):
            return True
    return False


def has_name_on_top(picture: Picture) -> bool:
    return TEXT in picture.part(*TOP)


def tells_no_secret(guest: Guest, *more: str) -> None:
    log = guest.output.lower()
    for secret in (*SECRETS, *more):
        assert secret.lower() not in log, "a secret is in the log"


def save(guest: Guest, name: str) -> None:
    guest.screenshot(ROOT / "target" / f"arriving-{name}.png")


# What each scene does, and what is around it. All of them need `KEYS`.
SCENES = [
    (
        "joins a new thermometer with one yes, and asks what it is for",
        join_with_one_yes,
        thermometer,
    ),
    (
        "opens the keys on the card of a new device",
        join_with_closed_keys,
        thermometer,
    ),
    (
        "asks for the password of the Wi-Fi if a new device cannot join with the old one",
        type_the_new_password,
        wrong_password,
    ),
    (
        "shows the output of a new device before anybody can switch it",
        look_at_an_output_first,
        with_an_output,
    ),
    (
        "gives no password to a new device beside a keyboard",
        use_another_port,
        beside_a_keyboard,
    ),
]
