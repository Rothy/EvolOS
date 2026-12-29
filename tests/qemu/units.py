"""Two computers in one home: a person starts a unit, and lets the other one in."""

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

REPLY_TIMEOUT = 60
# In the middle of the dialog that asks for them.
DIGITS = (740, 440, 1180, 560)
# In elements/src/style.rs.
TEXT = b"\xe9\xf1\xec"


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
    """The second computer. If something fails, it can be the one that shows why."""
    second = Guest(image, folder, devices=network.neighbor.devices(), keeps=True)
    try:
        yield second
    except Exception:
        report(second, folder, FAILED.with_stem(f"{FAILED.stem}-second"))
        raise
    finally:
        second.stop()


def start_unit(person: Person) -> None:
    """The unit "home". Afterwards, the list of devices is open."""
    person.ask("start a unit")
    person.look()
    person.type("home")
    person.press("ret")
    person.guest.expect("[network] others can connect: true", REPLY_TIMEOUT)
    person.look()


def let_in(person: Person, other: Person) -> None:
    """Begins in the open unit. The other one joins as "kitchen", and both show the
    unit at the end."""
    guest, second = person.guest, other.guest
    both = (person, other)
    person.look()
    person.press("shift-tab")
    person.press("ret")  # Let another EvolOS join
    person.look()
    person.type("kitchen")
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
    for one in both:
        one.press("tab")
        one.guest.key("ret")
    for one in both:
        one.guest.expect("[devices] joining: Joined", REPLY_TIMEOUT)
    guest.expect("other managers: 1, connected: 1, up to date: 1", REPLY_TIMEOUT)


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
