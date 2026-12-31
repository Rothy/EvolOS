"""Several computers in one home: a person starts a unit, lets the others in, and changes
the devices at each of them. See docs/adr/0051-units.md

The keys on the way through the chat are also in views/chat/src/remote/whole_tests.rs,
which needs no QEMU."""

from __future__ import annotations

import contextlib
import tempfile
import time
from collections.abc import Iterator
from functools import partial
from pathlib import Path
from typing import TYPE_CHECKING

from automation import allow_control
from build import ROOT
from devices import close_page, open_page, start_paired
from failed import FAILED, report
from fake_device import ADDRESS, LIGHT, FakeDevice
from fake_network import ARP, IPV4, FakeNetwork
from fat32 import write_image
from frames import packed
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# In the middle of the dialog that asks for them.
DIGITS = (740, 440, 1180, 560)
# In elements/src/style.rs.
TEXT = b"\xe9\xf1\xec"
AMBER = b"\xf2\xc1\x4e"
LIVING = b"\x6f\xd3\xb5"
CHOICE_SAVED = "[storage] saved what is kept about the unit"
MOVED = "changing the active manager"
UNREACHABLE = "other managers: 1, connected: 0"
# Seconds after which the last change is on the stick. EvolOS saves it at most every ten.
ALL_IS_SAVED = 15
ASKS_THE_OTHER = "[devices] asks the other manager for its devices"
SHOWS_ANOTHER = "[devices] another computer shows the devices"
# How a person calls the device at first, and later. The search finds it by four letters.
OLD_NAME, NEW_NAME = "Balcony", "Gate"
# On the page of a device, as it opens: its name, the sign of a warning below its state, and
# what it switches. That is only bright while it is on.
NAME_PLACE = (430, 76, 1480, 122)
WARNING = (440, 160, 700, 240)
SWITCHES = (1130, 250, 1480, 360)


def second_stick(person: Person) -> tuple[Path, Path]:
    """A new folder for the second computer, and a stick in it like the one of the
    first. Several scenes with two computers can follow each other."""
    here = person.shot.parent
    folder = Path(tempfile.mkdtemp(prefix="second-", dir=here))
    image = folder / "stick.img"
    write_image(here / "stick", image)
    return folder, image


@contextlib.contextmanager
def neighbor(image: Path, folder: Path, network: FakeNetwork) -> Iterator[Guest]:
    """Another computer in this network, with a folder of its own. If something fails,
    it can be the one that shows why."""
    guest = Guest(image, folder, devices=network.devices(), keeps=True)
    try:
        yield guest
    except Exception:
        report(guest, folder, FAILED.with_stem(f"{FAILED.stem}-{folder.name}"))
        raise
    finally:
        guest.stop()


def finish_first_start(*people: Person) -> None:
    """Nobody has used these computers before."""
    for one in people:
        one.guest.expect("[storage] saved the list of devices", BOOT_TIMEOUT)
        one.finish_setup()
    for one in people:
        one.guest.expect("[network] Online", REPLY_TIMEOUT)
        one.look()


def start_unit(person: Person) -> None:
    """The unit "home". Afterwards, the list of devices is open."""
    person.ask("start a unit")
    person.look()
    person.type("home")
    person.press("ret")
    person.guest.expect("[network] others can connect: true", REPLY_TIMEOUT)
    person.look()


def open_unit(person: Person) -> None:
    """From the list, as long as no device is in it."""
    for _ in ["Wi-Fi", "The unit"]:
        person.press("tab")
    person.press("ret")


def let_in(
    person: Person, other: Person, name: str = "kitchen", others: int = 1, always: bool = False
) -> None:
    """Begins in the open unit, which has so many others then. All may do always or
    never something at the new one, and at the first one too. Both show the unit at the
    end."""
    guest, second = person.guest, other.guest
    both = (person, other)
    person.look()
    for _ in ["What the others may do here", "Let another EvolOS join"]:
        person.press("shift-tab")
    person.press("ret")
    person.look()
    person.type(name)
    person.press("ret")
    guest.expect("[devices] joining: Allowed", REPLY_TIMEOUT)

    other.ask("join a unit")
    found = second.expect("[devices] found a unit", REPLY_TIMEOUT)
    second.expect("[devices] searched for units", REPLY_TIMEOUT, found)
    other.look()
    other.press("shift-tab")
    other.press("ret")
    for one in both:
        one.guest.expect("two people compare digits", REPLY_TIMEOUT)
    shown = [one.look().part(*DIGITS) for one in both]
    assert shown[0] == shown[1], "the same digits"
    assert TEXT in shown[0], "there are digits"
    log, there = len(guest.output), len(second.output)
    for one in both:
        one.press("tab")
        one.guest.key("ret")
    guest.expect("[devices] joining: Joined", REPLY_TIMEOUT, log)
    second.expect("[devices] joining: Joined", REPLY_TIMEOUT, there)
    all_there = f"other managers: {others}, connected: {others}, up to date: {others}"
    guest.expect(all_there, REPLY_TIMEOUT, log)
    # The first computer asks its person only once.
    if others == 1:
        say_what_others_may_do(person, always, log)
    say_what_others_may_do(other, always, there)


def say_what_others_may_do(person: Person, always: bool, log: int) -> None:
    """The question opens by itself after joining, and leads to the unit."""
    before = person.look()
    if always:
        select_always(person)
    else:
        person.press("esc")  # Whoever closes it has chosen never.
    assert person.look() != before
    # Otherwise it would come again after a power cut.
    person.guest.expect(CHOICE_SAVED, REPLY_TIMEOUT, log)


def select_always(person: Person) -> None:
    """Whoever may operate this computer may also see its screen."""
    for _ in ["Never", "Ask here", "Always"]:
        person.press("tab")
    person.press("ret")
    for _ in ["Ask here", "Never", "Save"]:
        person.press("shift-tab")
    person.press("ret")


def to_the_chat(person: Person) -> None:
    """From the unit, or from another dialog above the list of devices."""
    for _ in ["the dialog", "the list"]:
        person.look()
        person.guest.key("esc")
    person.look()


def take_over(person: Person) -> None:
    """The EvolOS in front of the person becomes the active manager."""
    log = len(person.guest.output)
    person.ask("take over the devices")
    person.look()
    person.press("tab")
    person.guest.key("ret")
    person.guest.expect("changing the active manager: Done", REPLY_TIMEOUT, log)


def join(person: Person, other: Person) -> None:
    """The second one has never been used before. The first one shows the unit at the end."""
    finish_first_start(other)
    person.guest.expect("[network] Online", REPLY_TIMEOUT)
    person.look()
    start_unit(person)
    person.press("esc")
    person.look()
    person.ask("show unit")
    let_in(person, other)
    to_the_chat(other)


def check_packets(network: FakeNetwork, device: FakeDevice, *names: str) -> None:
    """The names travel only encrypted, and only one computer talks to the device."""
    sent = b"".join(network.passed + network.neighbor.passed)
    assert b"home" in sent, "the name of the unit is known to all"
    for name in (LIGHT, OLD_NAME, "kitchen", *names):
        assert name.encode() not in sent, name
    for frame in network.neighbor.passed:
        kind = int.from_bytes(frame[12:14])
        # Where the packet goes, or whom it looks for.
        target = {IPV4: frame[30:34], ARP: frame[38:42]}.get(kind)
        assert target != packed(ADDRESS) and frame[:6] != device.mac, frame.hex()


def change_at_both(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, partial(change_from_kitchen, network=network))


def change_from_kitchen(
    guest: Guest, person: Person, device: FakeDevice, own: str, network: FakeNetwork
) -> None:
    """The first computer keeps the list. Somebody in the kitchen changes a device all the
    same, but only as long as the first one answers."""
    guest.expect("[devices] found 1 devices", BOOT_TIMEOUT)
    allow_control(person, device, own)
    folder, image = second_stick(person)
    with neighbor(image, folder, network.neighbor) as second:
        kitchen = type(person)(second, folder)
        join(person, kitchen)
        to_the_chat(person)
        second.expect(ASKS_THE_OTHER, REPLY_TIMEOUT)
        guest.expect(SHOWS_ANOTHER, REPLY_TIMEOUT)

        switch_from_kitchen(person, kitchen, device)
        name = rename_from_kitchen(person, kitchen)
        outputs = [guest.output]
        guest.stop()
        change_nothing_alone(kitchen, device, name)
        change_again(person, kitchen, device, name)
        outputs += [guest.output, second.output]
    for output in outputs:
        assert MOVED not in output, "the list never moved"
    check_packets(network, device, NEW_NAME)


def switch_from_kitchen(person: Person, kitchen: Person, device: FakeDevice) -> None:
    """Both have the page of the device open, and both show what was measured."""
    for one in (person, kitchen):
        open_page(one, OLD_NAME[:4].lower())
        assert not is_lit(one.look())
    assert not device.light_is_on()
    press_switch(kitchen)
    kitchen.wait("the light", lambda _: device.light_is_on())
    for one, name in ((person, "first"), (kitchen, "kitchen")):
        one.wait("that the light is on", is_lit)
        save_picture(one, f"switched-{name}")


def press_switch(kitchen: Person) -> None:
    """On the page of the device, as it opens. There, nobody is asked again."""
    for _ in ["All devices", "Tags", "parts", "Turn it on or off"]:
        kitchen.press("tab")
    kitchen.press("ret")


def rename_from_kitchen(person: Person, kitchen: Person) -> bytes:
    """The switch is still selected there. Returns how the new name looks, and by then it is
    on the stick of the first computer."""
    old = name_of(person.look())
    assert name_of(kitchen.look()) == old
    log = len(person.guest.output)
    for _ in [LIGHT, "Observe", "Control", "Change the setup", "Change the name"]:
        kitchen.press("tab")
    kitchen.press("ret")
    kitchen.look()
    for _ in OLD_NAME:
        kitchen.press("backspace")
    kitchen.type(NEW_NAME)
    kitchen.press("ret")
    person.wait("the new name", lambda now: name_of(now) != old)
    since = time.monotonic()
    name = name_of(person.look())
    save_picture(person, "renamed-first")

    # Only what has this name now opens there.
    close_page(kitchen)
    open_page(kitchen, NEW_NAME.lower())
    page = kitchen.look()
    assert name_of(page) == name and is_lit(page)
    save_picture(kitchen, "renamed-kitchen")
    person.guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT, log)
    time.sleep(max(0.0, since + ALL_IS_SAVED - time.monotonic()))
    return name


def change_nothing_alone(kitchen: Person, device: FakeDevice, name: bytes) -> None:
    """The first computer is off. The open page says so, and has no switch any more."""
    second = kitchen.guest
    assert not is_warned(kitchen.look())
    second.expect(UNREACHABLE, REPLY_TIMEOUT, second.output.rfind("connected: 1"))
    kitchen.wait("that the other computer does not answer", is_warned)
    page = kitchen.look()
    assert name_of(page) == name and not is_lit(page)
    save_picture(kitchen, "alone")

    # An order in the chat is not done either, and also not later.
    close_page(kitchen)
    log = len(second.output)
    kitchen.ask(f"turn off the {LIGHT}")
    kitchen.look()
    kitchen.use_card(1)
    second.expect("[devices] failed: NotReached", REPLY_TIMEOUT, log)
    kitchen.look()
    save_picture(kitchen, "alone-chat")
    assert device.light_is_on()


def change_again(person: Person, kitchen: Person, device: FakeDevice, name: bytes) -> None:
    guest, second = person.guest, kitchen.guest
    visits, log = device.visits, len(second.output)
    guest.cut_power(has_stick=True)
    second.expect(ASKS_THE_OTHER, BOOT_TIMEOUT, log)
    person.wait("a visit", lambda _: device.visits > visits)
    open_page(kitchen, NEW_NAME.lower())
    kitchen.wait("the switch", is_lit)
    page = kitchen.look()
    assert name_of(page) == name and not is_warned(page)
    assert device.light_is_on(), "what was not done stays so"
    save_picture(kitchen, "back")
    press_switch(kitchen)
    kitchen.wait("no light", lambda _: not device.light_is_on())
    kitchen.wait("that the light is off", lambda now: not is_lit(now))

    person.wait_for_chat()
    open_page(person, NEW_NAME.lower())
    page = person.look()
    assert name_of(page) == name and not is_lit(page)
    save_picture(person, "back-first")


def name_of(page: Picture) -> bytes:
    return page.part(*NAME_PLACE)


def is_warned(page: Picture) -> bool:
    return AMBER in page.part(*WARNING)


def is_lit(page: Picture) -> bool:
    return LIVING in page.part(*SWITCHES)


def save_picture(person: Person, name: str) -> None:
    person.guest.screenshot(ROOT / "target" / f"units-{name}.png")
