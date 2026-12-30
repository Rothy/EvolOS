"""A part of EvolOS has two tasks, a person says that one is done, and the power
goes right after it. Nothing of it is lost."""

from __future__ import annotations

import shutil
from pathlib import Path
from typing import TYPE_CHECKING

from build import compile_cell
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
SAVED = "[storage] saved the tasks"
BATTERY = "[automate] reporter: knows the battery of the window contact"
INVERTER = "[automate] reporter: knows the inverter is silent"


def add_reporter(stick: Path) -> None:
    """A test cell with tasks of its own, in the place of Automation."""
    shutil.copyfile(compile_cell("reporter"), stick / "EVOLOS" / "AUTOMATE.ELF")


def finish_task(guest: Guest, person: Person, image: Path) -> None:
    guest.expect(f"{BATTERY}: Open", BOOT_TIMEOUT)
    guest.expect("[tasks] tasks: 2, open: 2", REPLY_TIMEOUT)
    person.finish_setup()
    before = show_tasks(person)
    # The part still says the same again and again. It must not wear out the stick.
    log = len(guest.output)
    person.press("tab")
    person.press("ret")  # Done, of the newest task
    guest.expect("[tasks] a person says: Done", REPLY_TIMEOUT, log)
    guest.expect("[tasks] tasks: 2, open: 1", REPLY_TIMEOUT, log)
    guest.expect(f"{BATTERY}: Done", REPLY_TIMEOUT, log)
    guest.expect(SAVED, REPLY_TIMEOUT, log)
    assert person.look() != before
    assert guest.output.count("start tasks\n") == 1
    guest.stop()
    assert b"Change the battery" in image.read_bytes()


def find_tasks(guest: Guest, person: Person, image: Path) -> None:
    guest.expect(f"{BATTERY}: Done", BOOT_TIMEOUT)
    guest.expect(f"{INVERTER}: Open", REPLY_TIMEOUT)
    log = guest.expect("reporter: the inverter answers again", REPLY_TIMEOUT)
    guest.expect("[tasks] tasks: 2, open: 0", REPLY_TIMEOUT)
    guest.expect(SAVED, REPLY_TIMEOUT, log)
    person.wait_for_chat()
    finished = show_tasks(person)
    person.press("esc")

    log = len(guest.output)
    person.look()
    person.open_cells()
    person.restart_cell("tasks")
    guest.expect("start tasks\n", REPLY_TIMEOUT, log)
    guest.expect("[tasks] tasks: 2, open: 0", REPLY_TIMEOUT, log)
    guest.expect(f"{BATTERY}: Done", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_panel())
    assert show_tasks(person) == finished, "everything is there again"
    person.press("esc")
    person.shut_down()


def show_tasks(person: Person) -> Picture:
    chat = person.look()
    person.ask("show tasks")
    person.wait("the tasks", lambda now: now != chat)
    return person.look()
