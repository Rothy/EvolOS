"""A person signs in on a web page, first without cookies and then with them."""

from __future__ import annotations

from typing import TYPE_CHECKING

from fake_network import FakeNetwork
from fake_site import GRASS, SAND, SECRET
from page_script import AMBER, HEADER
from qemu import Guest
from web_page import BOOT_TIMEOUT, EVOLOS, FIRST_VIEW, QUESTION

if TYPE_CHECKING:
    from boot_test import Person, Picture

COOKIES = (1430, 28)
NAME = (100, 106)
GROUND = (1500, 700)


def is_club(now: Picture) -> bool:
    return now.shows_view() and now.color(*GROUND) == SAND


def title(now: Picture) -> bytes:
    return now.part(300, 6, 600, 28)


def wants_cookies(now: Picture) -> bool:
    return is_club(now) and AMBER in now.part(0, 0, now.width // 2, HEADER)


def enter(person: Person, over_button: bool = False) -> None:
    """Fills in the form with the keyboard, and sends it from the last field or over its button."""
    person.click(*NAME)
    person.type("me")
    person.press("tab")
    person.type("pea")
    person.look()
    if over_button:
        person.press("tab")
    person.press("ret")


def sign_in(guest: Guest, person: Person, network: FakeNetwork) -> None:
    site = network.github
    guest.expect("[network] Online", BOOT_TIMEOUT)
    guest.expect("[clock] time from the network", BOOT_TIMEOUT)
    person.finish_setup()
    person.ask("example.com/club")
    person.wait("the question", lambda now: now.shows_question(QUESTION))
    person.press("right")
    person.press("ret")
    person.wait("the form", is_club)
    club = title(person.look())

    enter(person, over_button=True)
    person.wait("the hint about cookies", wants_cookies)
    person.look()
    assert site.visits[-2:] == ["example.com/login", "example.com/members"]

    person.click(*COOKIES)
    # The last picture stays while the page loads again and takes no clicks. Only the title goes.
    person.wait("the form without the hint", lambda now: not wants_cookies(now) and title(now) == club)
    assert not any(site.cookies), "nobody allowed them before"
    enter(person)
    person.wait("the page for members", lambda now: now.shows_view() and now.color(*GROUND) == GRASS)
    person.look()
    assert (site.visits[-1], site.cookies[-1]) == ("example.com/members", SECRET)


def sign_in_again(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The choice stays after a restart, but the login does not."""
    guest.expect("[storage] found 1 views", BOOT_TIMEOUT)
    guest.expect("[clock] time from the network", BOOT_TIMEOUT)
    person.wait_for_chat()
    person.click(*EVOLOS)
    person.wait("the menu", lambda now: now.shows_menu())
    person.click(*FIRST_VIEW)
    person.wait("the form", is_club)
    assert not any(network.github.cookies)
    enter(person)
    person.wait("the page for members", lambda now: now.shows_view() and now.color(*GROUND) == GRASS)
    person.look()
