"""A person switches a device over Automation, which can do no harm by itself, not
even if somebody has taken it over."""

from __future__ import annotations

import re
import shutil
import time
from pathlib import Path
from typing import TYPE_CHECKING

from build import compile_cell
from devices import accept_functions, close_page, open_page, start_paired
from fake_device import LIGHT, FakeDevice
from fake_network import FakeNetwork
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# The card about something that nobody has described.
QUESTION = (440, 246)
# Seconds after its picture in which nobody can agree to the card.
TOO_EARLY = 0.5
# Bytes in one.
KEY = 32
SAVED = "[storage] saved the state of automation"
# Seconds between two of them, however often Automation wants it.
PAUSE = 10
# What the hostile cell logs of each message that it receives.
MESSAGE = re.compile(r"\[automate\] intruder: from (?:devices|chat) #\d+ \+\d+: ([0-9a-f]*)\n")


def use_automation(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, switch_thing)


def with_intruder(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """Another program takes the place of Automation, before the first start."""
    start_paired(guest, person, network, resist_intruder)


def replace_automation(stick: Path) -> None:
    shutil.copyfile(compile_cell("intruder"), stick / "EVOLOS" / "AUTOMATE.ELF")


def allow_control(
    person: Person,
    device: FakeDevice,
    own: str,
    functions: tuple[str, ...] = ("parts", LIGHT),
    rights: str = "observe,control",
) -> None:
    """The device accepts this EvolOS, and a person accepts its functions."""
    person.wait_for_chat()
    device.own(own, rights)
    person.wait("a visit", lambda _: device.visits > 0)
    open_page(person, "balc")
    accept_functions(person)
    for _ in ["All devices", "Tags", *functions, "Observe", "Control"]:
        person.press("tab")
    person.press("ret")
    close_page(person)


def switch_thing(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    guest.expect("[automate] things: 0, ready", BOOT_TIMEOUT)
    allow_control(person, device, own)
    show_things(person)
    off = person.look()
    choose_switch(person)
    press_switch(guest, person, device)
    log = len(guest.output)
    person.press("ret")  # Enter alone says no.
    guest.expect("[automate] not switched: Declined", REPLY_TIMEOUT, log)
    person.look()
    assert not device.light_is_on(), "a person said no"

    press_switch(guest, person, device)
    log = len(guest.output)
    person.press("right")
    person.press("ret")
    guest.expect("[automate] measured on", REPLY_TIMEOUT, log)
    assert device.light_is_on()
    on = person.look()
    assert on != off, "the list shows what was measured"
    leave_things(person)

    say_harmless(person)
    show_things(person)
    choose_switch(person)
    log = len(guest.output)
    person.press("ret")
    guest.expect("[automate] measured off", REPLY_TIMEOUT, log)
    assert not device.light_is_on()
    assert "the chat gets a question" not in guest.output[log:], "it is harmless"
    before = person.look()
    leave_things(person)

    person.look()
    visits, log = device.visits, len(guest.output)
    person.open_cells()
    person.restart_cell("automate")
    for step in ("gone", "connected", "the devices are here", "knows all things"):
        guest.expect(f"[devices] automation: {step}", REPLY_TIMEOUT, log)
    guest.expect("[automate] things: 1, ready", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_panel())
    show_things(person)
    choose_switch(person)
    assert person.look() == before, "everything is there again"
    guest.key("ret")
    guest.expect("[automate] measured on", REPLY_TIMEOUT, log)
    assert device.light_is_on()
    assert guest.output.count("start devices\n") == 1 and device.visits == visits
    person.look()
    leave_things(person)
    person.shut_down()


def show_things(person: Person) -> None:
    """The list beside the net of automations."""
    chat = person.look()
    person.ask("show my things")
    person.wait("the things", lambda now: now != chat)
    person.look()


def leave_things(person: Person) -> None:
    """Escape leads to the net first, and from there to the chat."""
    person.press("esc")
    person.look()
    person.press("esc")


def choose_switch(person: Person) -> None:
    for _ in ["Search", LIGHT]:
        person.press("tab")


def press_switch(guest: Guest, person: Person, device: FakeDevice, is_on: bool = False) -> None:
    """Nobody has said whether the light can do harm, so a person is asked. After
    that, the focus is on the switch again. `is_on` says how the light is before."""
    log = len(guest.output)
    person.press("ret")
    guest.expect("[devices] automation: the chat gets a question", REPLY_TIMEOUT, log)
    person.wait("the card", lambda now: now.shows_question(QUESTION))
    person.look()
    time.sleep(TOO_EARLY)
    assert device.light_is_on() == is_on, "nobody agreed yet"


def say_harmless(person: Person, before: tuple[str, ...] = ("parts",)) -> None:
    """On the page of the device."""
    person.look()
    open_page(person, "balc")
    for _ in ["All devices", "Tags", *before, "Turn off", LIGHT]:
        person.press("tab")
    person.press("ret")
    person.look()
    person.type("lamp at the gate")
    person.press("tab")
    person.press("ret")  # Harmless
    person.look()
    for _ in ["Can do harm", "Cancel", "Save"]:
        person.press("tab")
    person.press("ret")
    close_page(person)


def allow_setup(person: Person, functions: tuple[str, ...]) -> None:
    """After control. From here on, the page has more buttons."""
    person.look()
    open_page(person, "balc")
    rights = ["Observe", "Control", "Change the setup"]
    for _ in ["All devices", "Tags", *functions, "Turn on", LIGHT, *rights]:
        person.press("tab")
    person.press("ret")
    close_page(person)


def resist_intruder(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    steps = ("connected for Control", "connected for Automation", "flooded devices with", "asked ")
    for step in steps:
        guest.expect(f"[automate] intruder: {step}", BOOT_TIMEOUT)
    person.wait_for_chat()
    chat = person.look()
    allow_control(person, device, own)
    attack = guest.expect("intruder: wants something that can do harm", REPLY_TIMEOUT)
    began = time.monotonic()
    before = person.look()
    # The attack may have begun before this picture.
    assert before == chat and not before.shows_question(QUESTION), "nobody is asked"
    while " carried out\n" not in guest.output[attack:]:
        assert person.glance() == before, "nobody is asked"
        assert not device.light_is_on(), "nobody agreed"
    saved = guest.output[attack:].count(SAVED)
    # One may still be on its way when the attack begins, and one follows at once.
    most = (time.monotonic() - began) / PAUSE + 2
    assert 1 <= saved <= most, f"{saved} times saved, at most {most:.1f}"
    wishes, done = re.search(r"intruder: (\d+) wishes, (\d+) carried out", guest.output).groups()
    assert int(wishes) > 10 and done == "0", (wishes, done)
    guest.expect(": on purpose", REPLY_TIMEOUT, attack)
    guest.expect("start automate\n", REPLY_TIMEOUT, attack)
    assert guest.output.count("start devices\n") == 1
    assert "[display] shows this screen" not in guest.output, "nobody asked for it"

    log = len(guest.output)
    person.ask(f"turn on the {LIGHT}")
    person.look()
    assert not device.light_is_on(), "nobody agreed yet"
    person.use_card(1)
    guest.expect("[devices] measured on", REPLY_TIMEOUT, log)
    assert device.light_is_on()
    check_received(guest.output, person.shot.parent / "kept" / "SAVED", own, device.key)
    person.shut_down()


def check_received(log: str, saved: Path, own: str, device: str) -> None:
    """It got neither a key nor a right, whatever it did."""
    handles = set(re.findall(r"automate receives \d+: (\S*)", log))
    assert handles == {"channel"}, handles
    received = [bytes.fromhex(message) for message in MESSAGE.findall(log)]
    assert any(LIGHT.encode() in message for message in received), "the messages are found"
    # The private key of this EvolOS is there, and the key of the device.
    secret = (saved / "DEVICES.DAT").read_bytes().rstrip(b"\0")
    known = {secret[at : at + KEY] for at in range(len(secret) - KEY + 1)}
    assert bytes.fromhex(device) in known, "the keys are found"
    known.add(bytes.fromhex(own))
    for message in received:
        parts = (message[at : at + KEY] for at in range(len(message) - KEY + 1))
        assert known.isdisjoint(parts), message.hex()
