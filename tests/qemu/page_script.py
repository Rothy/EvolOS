"""A person lets a web page run its scripts, and two of them go too far."""

from __future__ import annotations

from typing import TYPE_CHECKING

from fake_network import FakeNetwork
from fake_site import BRICK, GRASS, SAND, SKY
from qemu import Guest
from web_page import BOOT_TIMEOUT, FIRST_VIEW, EVOLOS, QUESTION, REPLY_TIMEOUT, shows

if TYPE_CHECKING:
    from boot_test import Person, Picture

HEADER = 56
AMBER = b"\xf2\xc1\x4e"
JAVASCRIPT = (1555, 28)
NEWS = (100, 206)
MORE = (100, 306)
LOOP = (100, 406)
MEMORY = (100, 506)
GROUND = (1500, 700)


def says_problem(now: Picture) -> bool:
    return AMBER in now.part(0, 0, now.width // 2, HEADER)


def is_plain(now: Picture) -> bool:
    return now.shows_view() and now.color(*GROUND) == SAND


def allow_scripts(guest: Guest, person: Person, network: FakeNetwork) -> None:
    site = network.github
    log = guest.expect("[network] Online", BOOT_TIMEOUT)
    guest.expect("[clock] time from the network", BOOT_TIMEOUT)
    person.finish_setup()
    person.ask("example.com/shop")
    person.wait("the question", lambda now: now.shows_question(QUESTION))
    person.press("right")
    person.press("ret")
    person.wait("the page without its script", is_plain)
    person.look()
    assert set(site.visits) == {"example.com/shop"}
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)

    log = len(guest.output)
    person.click(*JAVASCRIPT)
    person.wait("what the script draws", shows(SKY))
    now = person.look()
    assert now.color(*GROUND) == GRASS and not says_problem(now)
    assert site.visits.count("example.com/stock.json") == 1
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)
    person.click(*MORE)
    person.wait("the timer that the click starts", shows(BRICK))
    person.look()

    person.click(*LOOP)
    person.wait("the end of the scripts", says_problem)
    now = person.look()
    assert now.color(*GROUND) == GRASS and now.color(*NEWS) == BRICK, "the page stays"


def find_scripts(guest: Guest, person: Person, network: FakeNetwork) -> None:
    guest.expect("[storage] found 1 views", BOOT_TIMEOUT)
    guest.expect("[clock] time from the network", BOOT_TIMEOUT)
    person.wait_for_chat()
    person.click(*EVOLOS)
    person.wait("the menu", lambda now: now.shows_menu())
    person.look()
    person.click(*FIRST_VIEW)
    person.wait("the choice from the last session", shows(SKY))
    person.look()

    log = len(guest.output)
    person.click(*MEMORY)
    person.wait("the page without scripts", lambda now: is_plain(now) and says_problem(now))
    person.look()
    guest.expect("[storage] saved a view", REPLY_TIMEOUT, log)
