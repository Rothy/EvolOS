"""Three computers in one home see how the others are and restart them, also one whose
chat hangs. See docs/adr/0073-operate-another-evolos.md

The keys are also in views/chat/src/remote/whole_tests.rs, which needs no QEMU."""

from __future__ import annotations

import mmap
import time
from pathlib import Path
from typing import TYPE_CHECKING

from build import compile_cell
from fake_network import FakeNetwork
from fat32 import write_image
from qemu import Guest
from units import CHOICE_SAVED, finish_first_start, let_in, neighbor, open_unit, start_unit

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# The page shows minutes, and asks every ten seconds.
PAGE_TIMEOUT = 90
WANTED = "remote: a manager wants Restart"
AGREED = "remote: agreed to Restart"
ACCEPTED = "remote: Restart was accepted"
ALONE = "remote: the chat does not answer, so this computer restarts without it"
REFUSED = "remote: refused: Never"
# This cell has no program on the stick of the kitchen.
MISSING = "SHARING.ELF"
CONNECTED = "connected: 1, up to date: 1"
ENDED = "the visit at the other manager ended"
UNREACHABLE = "other managers: 2, connected: 0"


def operate_other_computers(guest: Guest, person: Person, network: FakeNetwork) -> None:
    folder = person.shot.parent
    stick = folder / "stick"
    images = [folder / name / "stick.img" for name in ("kitchen", "attic")]
    kitchen_image, attic_image = images
    for image in images:
        image.parent.mkdir()
    write_image(stick, attic_image)
    (stick / "EVOLOS" / MISSING).unlink()
    write_image(stick, kitchen_image)
    chat = (stick / "EVOLOS" / "CHAT.ELF").read_bytes()
    stuck = compile_cell("stuck").read_bytes().ljust(len(chat), b"\0")

    networks = network.neighbors
    with (
        neighbor(kitchen_image, kitchen_image.parent, networks[0]) as second,
        neighbor(attic_image, attic_image.parent, networks[1]) as third,
    ):
        kitchen = type(person)(second, kitchen_image.parent)
        attic = type(person)(third, attic_image.parent)
        become_a_unit(person, kitchen, attic)

        # Up over what others may do here, letting somebody in, and the attic.
        open_page(person, 4, failed="1")
        select_restart(person)
        outputs = [restart(person, kitchen)]
        second.cut_power(has_stick=True)
        connects_by_itself(kitchen)

        # Nobody is asked again after the start.
        kitchen.ask("show unit")
        open_page(kitchen, 3, failed="0")
        select_restart(kitchen)
        outputs += [restart(kitchen, person), second.output]

        # The first one stays off now. It has started the unit and has the devices.
        open_page(attic, 2, failed="1")
        select_restart(attic)
        outputs.append(restart(attic, kitchen))
        # The open page loses the button "Remove" then, which is no news of the kitchen.
        counts_as_away(attic)

        # The most important case: nobody is there, and the chat hangs.
        second.stop()
        replace(kitchen_image, chat, stuck)
        log, page = len(third.output), attic.look()
        second.cut_power(has_stick=True)
        second.expect("[chat] stuck: hangs from now on", BOOT_TIMEOUT)
        third.expect(says("unknown"), BOOT_TIMEOUT, log)
        wait_for_news(attic, page)
        attic.look()
        # The buttons were gone, so nothing is selected.
        select_restart(attic)
        outputs.append(restart(attic, kitchen))
        assert ALONE in outputs[-1]
        second.stop()
        replace(kitchen_image, stuck, chat)
        log, page = len(third.output), attic.look()
        second.cut_power(has_stick=True)
        third.expect(says("1"), BOOT_TIMEOUT, log)
        wait_for_news(attic, page)
        attic.look()
        select_restart(attic)
        second.expect("[network] Online", BOOT_TIMEOUT)
        kitchen.wait_for_chat()
        kitchen.look()

        refuse_everything(kitchen, attic)
        outputs += [second.output, third.output, guest.output]
    check(outputs, [network, *networks])


def become_a_unit(person: Person, kitchen: Person, attic: Person) -> None:
    """Everybody may always operate every computer. All show the unit at the end."""
    finish_first_start(person, kitchen, attic)
    start_unit(person)
    open_unit(person)
    let_in(person, kitchen, always=True)
    let_in(person, attic, "attic", others=2, always=True)


def says(failed: str) -> str:
    return f"failed cells: {failed}\n"


def open_page(person: Person, steps: int, failed: str) -> None:
    """From the open unit. The last computer in it is just above the buttons."""
    log = len(person.guest.output)
    person.look()
    for _ in range(steps):
        person.press("shift-tab")
    person.press("ret")
    log = person.guest.expect("remote: another computer has version ", REPLY_TIMEOUT, log)
    person.guest.expect(says(failed), REPLY_TIMEOUT, log)
    person.look()


def select_restart(person: Person) -> None:
    install = "Look for a new version and install it"
    for _ in ["Operate", "See the screen", install, "Restart"]:
        person.press("tab")


def restart(person: Person, other: Person) -> str:
    """The button is selected. Returns what the other computer said until its end."""
    log, there = len(person.guest.output), len(other.guest.output)
    person.guest.key("ret")
    person.guest.expect(ACCEPTED, REPLY_TIMEOUT, log)
    other.guest.wait_for_end("guest-reset", REPLY_TIMEOUT)
    said = other.guest.output
    wanted = said.index(WANTED, there)
    assert said.index(AGREED, wanted) > wanted
    return said


def connects_by_itself(person: Person) -> None:
    """Nobody touches it after the start."""
    person.guest.expect(CONNECTED, BOOT_TIMEOUT)
    person.guest.expect("[network] members can call: true", REPLY_TIMEOUT)
    person.wait_for_chat()
    person.look()


def counts_as_away(person: Person) -> None:
    """The computer with the list is off. Ten seconds after the line to it ended, the
    unit comes once more."""
    ended = person.guest.expect(ENDED, REPLY_TIMEOUT)
    person.guest.expect(UNREACHABLE, REPLY_TIMEOUT, ended)


def refuse_everything(kitchen: Person, attic: Person) -> None:
    """The page at the attic is still open, with a button that is not true any more."""
    kitchen.ask("show unit")
    kitchen.look()
    for key in ("shift-tab", "ret"):  # What the others may do here
        kitchen.press(key)
    kitchen.look()
    for _ in ["the last button", "Never"]:
        kitchen.press("tab")
    kitchen.press("ret")
    kitchen.press("shift-tab")
    log, there = len(attic.guest.output), len(kitchen.guest.output)
    # Then it has just asked, and does so again only after ten seconds.
    wait_for_news(attic, attic.look())
    kitchen.press("ret")  # Save
    attic.guest.key("ret")
    attic.guest.expect(REFUSED, REPLY_TIMEOUT, log)
    refused = kitchen.guest.expect(REFUSED, REPLY_TIMEOUT, there)
    assert WANTED in kitchen.guest.output[there:refused]
    kitchen.guest.expect(CHOICE_SAVED, REPLY_TIMEOUT, there)
    attic.look()
    assert kitchen.guest.is_running() and AGREED not in kitchen.guest.output


def wait_for_news(person: Person, before: Picture) -> None:
    """The open page has shown this before."""
    deadline = time.monotonic() + PAGE_TIMEOUT
    while person.glance() == before:
        assert time.monotonic() < deadline, "the page asks again and again"


def replace(image: Path, old: bytes, new: bytes) -> None:
    """In a stick that keeps everything else, while its computer is off."""
    assert len(old) == len(new)
    with image.open("r+b") as disk, mmap.mmap(disk.fileno(), 0) as content:
        at = content.find(old)
        assert at >= 0 and content.find(old, at + 1) < 0, "the file is there once"
        content[at : at + len(new)] = new


def check(outputs: list[str], networks: list[FakeNetwork]) -> None:
    """Nobody became the active manager for this, and the names stay in the unit."""
    for output in outputs:
        assert "changing the active manager" not in output
        for line in output.splitlines():
            if "remote: " in line:
                assert "kitchen" not in line and "attic" not in line, line
    sent = b"".join(frame for network in networks for frame in network.passed)
    assert b"home" in sent, "the name of the unit is known to all"
    for name in (b"kitchen", b"attic"):
        assert name not in sent, name
