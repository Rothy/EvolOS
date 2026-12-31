"""Several computers in one home: a person starts a unit, and lets the others in.

The keys on the way through the chat are also in views/chat/src/remote/whole_tests.rs,
which needs no QEMU."""

from __future__ import annotations

import contextlib
import tempfile
from collections.abc import Iterator
from pathlib import Path
from typing import TYPE_CHECKING

from failed import FAILED, report
from fake_network import FakeNetwork
from fat32 import write_image
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# In the middle of the dialog that asks for them.
DIGITS = (740, 440, 1180, 560)
# In elements/src/style.rs.
TEXT = b"\xe9\xf1\xec"
CHOICE_SAVED = "[storage] saved what is kept about the unit"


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
