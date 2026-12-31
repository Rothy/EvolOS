"""A person opens a web page, keeps it and finds it again after a restart."""

from __future__ import annotations

import shutil
import tomllib
from pathlib import Path
from typing import TYPE_CHECKING

from build import CELL_TARGET, ROOT, compile_package
from fake_network import FakeNetwork
from fake_site import BRICK, GRASS, SAND, SKY
from qemu import Guest
from versions import TEST_ROOT

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
QUESTION = (440, 190)
EVOLOS = (78, 28)
SOIL = (100, 380)
NEIGHBORS = (100, 480)
SEARCH = (100, 680)
PREVIOUS = (1278, 28)
MISSING = (1258, 28)
SERVICES = 1710
RUNNING = b"\x6f\xd3\xb5"
END = (1552, 1042)
# The lowest place that the bar beside the cells reaches.
BAR = (1912, 1070)
BAR_COLOR = b"\x62\x88\x7f"
# The name of the chosen cell and what it may do, beside the pointer.
DETAILS = (1524, 840, 1700, 1010)
AGAIN = (776, 580)
FIRST_VIEW = (187, 285)


def trust_test_sites(stick: Path) -> None:
    """The real program trusts nobody here, so this stick gets one for tests."""
    folder = ROOT / "target" / "test-root"
    root = (ROOT / "tests" / "certificates" / "root.pem").read_text(encoding="utf-8")
    built = compile_package("evolos-fetcher", CELL_TARGET, folder, for_test={TEST_ROOT: root})
    shutil.copyfile(built / "fetcher", stick / "EVOLOS" / "FETCHER.ELF")


def blitz() -> str:
    setting = ROOT / "views" / "page" / "blitz.toml"
    return tomllib.loads(setting.read_text(encoding="utf-8"))["commit"]


def shows(color: bytes):
    return lambda now: color in now.pixels


def last_service(now: Picture) -> tuple[int, int]:
    """The cells of open views stand below all other services."""
    rows = [y for y in range(now.height) if now.color(SERVICES, y) == RUNNING]
    return SERVICES, rows[-1] - 4


def is_at_the_end(now: Picture) -> bool:
    return now.color(*BAR) == BAR_COLOR


def end_view(guest: Guest, person: Person) -> None:
    """Ends the cell of the open view and opens the view again."""
    log = len(guest.output)
    before = person.look()
    person.click(*EVOLOS)
    person.wait("the cells", lambda now: now.shows_menu())
    person.move(SERVICES, 500)
    assert not is_at_the_end(person.look())
    guest.wheel_down(20)
    # A busy PC rests before and while it scrolls, and the click would miss the cell.
    person.wait("the end of the list", is_at_the_end)
    cells = person.look()
    person.click(*last_service(cells))
    person.wait("the chosen cell", lambda now: now.part(*DETAILS) != cells.part(*DETAILS))
    guest.wheel_down(20)
    person.wait("the end of the list", is_at_the_end)
    person.look()
    person.click(*END)
    guest.expect("end view 1", REPLY_TIMEOUT, log)
    assert "end chat" not in guest.output
    person.click(*EVOLOS)
    person.wait("the notice", lambda now: not now.shows_menu() and now.pixels != before.pixels)
    person.look()
    person.click(*AGAIN)


def open_page(guest: Guest, person: Person, network: FakeNetwork) -> None:
    site = network.github
    guest.expect("[storage] found 0 views", BOOT_TIMEOUT)
    log = guest.expect("[network] Online", BOOT_TIMEOUT)
    guest.expect("[clock] time from the network", BOOT_TIMEOUT)
    person.finish_setup()

    person.ask("example.com")
    person.wait("the question", lambda now: now.shows_question(QUESTION))
    person.look()
    person.press("ret")  # Enter alone says no.
    person.wait("the chat", lambda now: not now.shows_question(QUESTION))
    assert not site.names, "nobody agreed yet"

    person.press("ret")  # The address is still in the field.
    person.wait("the question", lambda now: now.shows_question(QUESTION))
    person.press("right")
    person.press("ret")
    person.wait("the page", lambda now: now.shows_view() and shows(BRICK)(now))
    # The running cell was built from the commit that the setting names.
    guest.expect(f"Blitz {blitz()}", REPLY_TIMEOUT, log)
    first = person.look()
    assert SKY in first.pixels and GRASS in first.pixels and SAND not in first.pixels
    assert set(site.visits) == {
        "example.com/",
        "www.example.com/style.css",
        "example.com/picture.png",
    }
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)

    person.click(*SOIL)
    # The old address leads to a new one on the same site.
    person.wait("the next page", lambda now: SAND in now.pixels and SKY not in now.pixels)
    assert site.visits[-2:] == ["example.com/old", "example.com/soil"]
    person.look()
    person.click(*PREVIOUS)
    person.wait("the first page", shows(BRICK))
    person.look()

    person.click(*SEARCH)
    person.type("soil")
    person.look()
    person.press("ret")
    person.wait("what the search finds", lambda now: SAND in now.pixels and SKY not in now.pixels)
    assert site.visits[-1] == "example.com/find?q=soil"
    person.click(*PREVIOUS)
    person.wait("the first page", shows(BRICK))
    person.look()

    site.visits.clear()
    person.click(*NEIGHBORS)
    person.wait("the question about another site", lambda now: now.shows_question(QUESTION))
    person.look()
    person.press("ret")
    person.wait("the first page", lambda now: not now.shows_question(QUESTION))
    person.click(*MISSING)
    person.wait("the question about files", lambda now: now.shows_question(QUESTION))
    person.look()
    assert not site.visits, "nobody agreed yet"
    person.press("right")
    person.press("ret")
    person.wait("the missing picture", lambda now: SAND in now.pixels and BRICK in now.pixels)
    assert "example.org/shared.png" in site.visits
    person.look()

    end_view(guest, person)
    person.wait("the page again", shows(BRICK))
    person.look()


def find_page(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The person agreed in the last session, so nothing asks again."""
    log = guest.expect("[storage] found 1 views", BOOT_TIMEOUT)
    guest.expect("[clock] time from the network", BOOT_TIMEOUT, log)
    person.wait("the chat", lambda now: not now.shows_question(QUESTION))
    person.look()
    assert not network.github.names, "nothing loads by itself"

    person.click(*EVOLOS)
    person.wait("the menu", lambda now: now.shows_menu())
    person.look()
    person.click(*FIRST_VIEW)
    person.wait("the page from the menu", shows(BRICK))
    person.look()
    person.press("esc")
    person.wait("the chat", lambda now: BRICK not in now.pixels)
    person.ask("example")
    person.wait("the page by its name", shows(BRICK))
    person.look()
    assert set(network.github.names) == {"example.com", "www.example.com", "example.org"}
