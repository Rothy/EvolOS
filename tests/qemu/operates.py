"""One computer in a home uses mouse and keyboard of another one, with nobody there. See
docs/adr/0073-operate-another-evolos.md

The keys and clicks are also in views/chat/src/remote/whole_tests/operates.rs, which needs
no QEMU."""

from __future__ import annotations

import time
from functools import partial
from operator import ne
from typing import TYPE_CHECKING

from fake_network import FakeNetwork
from qemu import Guest
from remote import check, open_page
from sees import (
    ASKED,
    AT_THE_FRAME,
    BOOT_TIMEOUT,
    FIRST_PICTURE,
    FRAME,
    HEADER,
    IS_ALONE,
    PICTURE_TIMEOUT,
    REPLY_TIMEOUT,
    SIGN,
    STOPPED,
    press,
)
from units import (
    finish_first_start,
    let_in,
    neighbor,
    open_unit,
    second_stick,
    start_unit,
    to_the_chat,
)

if TYPE_CHECKING:
    from boot_test import Person, Picture

ACCEPTED = "remote: Operate was accepted"
BEGINS = "remote: begins: Operate"
CLOSED = "remote: over: Closed"
OVER = "remote: over: "
LOST = OVER + "Line"
CONNECTED = "connected: 1, up to date: 1"
UNREACHABLE = "other managers: 1, connected: 0"
# Bytes in a second, and seconds on the way. The click leaves long before the person can see
# the card, and the line is good enough that it leaves at all.
SLOW = 40_000
FAR = 0.3
SCREEN = (1920, 1080)
# The view shows all of the other screen, a little smaller. It begins below the header and
# ends where the strip at the bottom begins.
VIEW = (1920, 1080 - 2 * HEADER)
# How far apart the places are where both screens are compared, and at how many of them there
# may be a pointer.
STEP = 30
POINTERS = 4
# More than the second of `READ` in views/afar/src/operating.rs.
READ = 1.5
# In elements/src/style.rs.
AMBER = b"\xf2\xc1\x4e"
PINK = b"\xf2\x87\x9b"
RAISED = b"\x18\x30\x2d"
TEXT = b"\xe9\xf1\xec"
# So many points beside each other, four apart.
WIDE = 8
HIGH = 6
# The gear at the upper right corner, which opens Setup and closes it.
GEAR = (SCREEN[0] - 30, 16)
# The field for a message, with what is written there.
WRITING = (584, 850, 1330, 1080 - FRAME)
# The keys of a US keyboard for this text, and those of a German one.
TEXT_ON_US = ("y", "e", "s", "shift-2", "z")
TEXT_ON_GERMAN = ("z", "e", "s", "alt_r-q", "y")
WRITTEN = "yes@z"


def operate_another_computer(guest: Guest, person: Person, network: FakeNetwork) -> None:
    folder, image = second_stick(person)
    with neighbor(image, folder, network.neighbor) as second:
        kitchen = type(person)(second, folder)
        finish_first_start(person, kitchen)
        start_unit(person)
        open_unit(person)
        let_in(person, kitchen, always=True)

        # From here on, nobody touches the kitchen. It is only looked at.
        open_page(person, 3, failed="0")
        begin(person, second)
        assert kitchen.look().color(*AT_THE_FRAME) == SIGN
        close_the_unit(person, kitchen)
        open_setup(person, kitchen)
        write_with_another_keyboard(person, kitchen)
        meet_a_card(person, kitchen, network)
        cut_the_line(person, kitchen, network)
        outputs = [restart(person, kitchen)]

        second.cut_power(has_stick=True)
        come_back(person, kitchen)
        outputs += [second.output, guest.output]
    for output in outputs:
        assert STOPPED not in output and ASKED not in output, "nobody is there"
        assert WRITTEN not in output, "no log has a letter"
    check(outputs, [network, network.neighbor])


def begin(person: Person, there: Guest) -> None:
    """From the open page, or from the card above the last picture. It is the first button
    of both. Then every key is for the other computer."""
    person.look()
    log, beyond = len(person.guest.output), len(there.output)
    press(person, "tab", "ret")
    person.guest.expect(ACCEPTED, REPLY_TIMEOUT, log)
    there.expect(BEGINS, REPLY_TIMEOUT, beyond)
    person.guest.expect(FIRST_PICTURE, PICTURE_TIMEOUT, log)
    person.look()


def leave(person: Person, there: Guest) -> None:
    beyond = len(there.output)
    person.press("ctrl-esc")
    there.expect(CLOSED, REPLY_TIMEOUT, beyond)
    there.expect(IS_ALONE, REPLY_TIMEOUT, beyond)
    person.look()


def close_the_unit(person: Person, kitchen: Person) -> None:
    """As `to_the_chat`, but there. No key is pressed twice, so one that gets lost is still
    an error."""
    for what in ["the list there", "the chat there"]:
        before = kitchen.look()
        person.guest.key("esc")
        kitchen.wait(what, partial(ne, before))
        see_the_same(person, kitchen)


def see_the_same(person: Person, kitchen: Person) -> None:
    """A click or a key counts only for what the person saw. On a busy PC, the picture needs
    seconds, and until then the screen of the person rests too. So before the next one, wait
    until it is there. The kitchen can rest as well before it draws the next thing, so this
    looks there again at the end."""
    deadline = time.monotonic() + PICTURE_TIMEOUT
    while time.monotonic() < deadline:
        there = kitchen.look()
        person.wait("what the other computer shows", partial(shows_the_same, there))
        person.look()
        if kitchen.glance() == there:
            return
    raise AssertionError("The other computer never rests")


def shows_the_same(there: Picture, now: Picture) -> bool:
    places = [
        (x, y)
        for x in range(STEP, SCREEN[0] - STEP, STEP)
        for y in range(STEP, SCREEN[1] - STEP, STEP)
        if is_plain(there, x, y)
    ]
    assert len(places) > POINTERS
    different = (now.color(*in_view(place)) != there.color(*place) for place in places)
    return sum(different) <= POINTERS


def read_the_header(person: Person) -> None:
    """After something that did not count, a key counts only if the person can have read
    that. So the last sentence has to stand there for a while."""
    before, since = person.glance().header(), time.monotonic()
    deadline = since + REPLY_TIMEOUT
    while time.monotonic() < deadline:
        now = person.glance().header()
        if now != before:
            before, since = now, time.monotonic()
        elif time.monotonic() - since >= READ:
            assert AMBER in now, "it says what did not count"
            return
    raise AssertionError("The header never rests")


def is_plain(picture: Picture, x: int, y: int) -> bool:
    """Only there, a smaller picture has exactly the same color."""
    around = {picture.color(x + dx, y + dy) for dx in (-4, 0, 4) for dy in (-4, 0, 4)}
    return len(around) == 1


def open_setup(person: Person, kitchen: Person) -> None:
    """With the mouse, and closes it with a key."""
    assert not shows_setup(kitchen.look())
    click(person, GEAR)
    kitchen.wait("EvolOS Setup there", shows_setup)
    see_the_same(person, kitchen)
    person.press("esc")
    kitchen.wait("the chat there", lambda now: not shows_setup(now))
    see_the_same(person, kitchen)


def write_with_another_keyboard(person: Person, kitchen: Person) -> None:
    """The letters are those on the keys of the person, whatever the kitchen has."""
    # The first letter takes away a hint, if there is one.
    press(person, "x", "backspace")
    empty = kitchen.look().part(*WRITING)
    press(person, *TEXT_ON_US)
    written = kitchen.look().part(*WRITING)
    assert written != empty
    press(person, *["backspace"] * len(WRITTEN))
    assert kitchen.look().part(*WRITING) == empty

    leave(person, kitchen.guest)
    to_the_chat(person)
    person.ask("switch keyboard to german")
    person.look()
    person.ask("show unit")
    person.look()
    # As in `open_page`, but the log names the version there only once.
    press(person, *["shift-tab"] * 3, "ret")
    begin(person, kitchen.guest)
    press(person, *TEXT_ON_GERMAN)
    assert kitchen.look().part(*WRITING) == written, "the same letters"
    press(person, *["backspace"] * len(WRITTEN))
    assert kitchen.look().part(*WRITING) == empty


def meet_a_card(person: Person, kitchen: Person, network: FakeNetwork) -> None:
    """The card opens there while the click is on its way, and the click is exactly where
    the button to shut down is then."""
    shut_down = ask_for_power(person, kitchen)
    middle = middle_of(shut_down)
    person.press("esc")
    kitchen.wait("no card there", lambda now: pink_button(now) is None)
    see_the_same(person, kitchen)
    point(person, middle)
    person.type("shut down")
    before = person.look()
    assert AMBER not in before.header()

    network.be_slow(SLOW, FAR)
    person.guest.key("ret")
    person.guest.hold(True)
    person.guest.hold(False)
    person.wait("why the click did nothing", lambda now: AMBER in now.header())
    network.be_fast()
    # The answer to the click can be here before the card is drawn there. A key for a card
    # that the person has not seen would not count either.
    kitchen.wait("the card is still there", lambda now: pink_button(now) == shut_down)
    see_the_same(person, kitchen)
    assert pink_button(kitchen.look()) == shut_down, "the card is still there"
    read_the_header(person)
    assert kitchen.guest.is_running()
    person.press("esc")
    kitchen.wait("no card there", lambda now: pink_button(now) is None)
    person.wait("no trouble any more", lambda now: AMBER not in now.header())


def cut_the_line(person: Person, kitchen: Person, network: FakeNetwork) -> None:
    """With the button down, above the one that shuts down."""
    shut_down = ask_for_power(person, kitchen)
    log, beyond = len(person.guest.output), len(kitchen.guest.output)
    point(person, middle_of(shut_down))
    person.guest.hold(True)
    person.look()
    network.cut()
    person.guest.expect(LOST, REPLY_TIMEOUT, log)
    kitchen.guest.expect(LOST, REPLY_TIMEOUT, beyond)
    kitchen.guest.expect(IS_ALONE, REPLY_TIMEOUT, beyond)
    person.guest.hold(False)
    # Without a word for so long, both take the other one for switched off.
    person.guest.expect(UNREACHABLE, REPLY_TIMEOUT, log)
    kitchen.guest.expect(UNREACHABLE, REPLY_TIMEOUT, beyond)
    log, beyond = len(person.guest.output), len(kitchen.guest.output)
    network.mend()
    person.guest.expect(CONNECTED, BOOT_TIMEOUT, log)
    kitchen.guest.expect(CONNECTED, BOOT_TIMEOUT, beyond)
    alone = kitchen.look()
    assert alone.color(*AT_THE_FRAME) != SIGN
    assert pink_button(alone) is not None, "the card is still there"
    assert kitchen.guest.is_running()


def restart(person: Person, kitchen: Person) -> str:
    """The card is still open there, and now a click agrees. Returns what the kitchen said
    until its end."""
    begin(person, kitchen.guest)
    log = len(person.guest.output)
    shut_down = pink_button(kitchen.look())
    assert shut_down is not None
    # The one that restarts is beside it.
    _, top, right, bottom = shut_down
    click(person, (right + 50, (top + bottom) // 2))
    kitchen.guest.wait_for_end("guest-reset", REPLY_TIMEOUT)
    person.guest.expect(OVER, REPLY_TIMEOUT, log)
    person.look()
    return kitchen.guest.output


def come_back(person: Person, kitchen: Person) -> None:
    """Always means always, also after a start with nobody there."""
    there = kitchen.guest
    there.expect(CONNECTED, BOOT_TIMEOUT)
    there.expect("[network] members can call: true", REPLY_TIMEOUT)
    kitchen.wait_for_chat()
    begin(person, there)
    press(person, "x")
    written = kitchen.look().part(*WRITING)
    press(person, "backspace")
    assert kitchen.look().part(*WRITING) != written
    leave(person, there)
    sent = there.expect("[remote] sent ", REPLY_TIMEOUT)
    there.expect(" KB", REPLY_TIMEOUT, sent)


def ask_for_power(person: Person, kitchen: Person) -> tuple[int, int, int, int]:
    """The card is open there. Returns where its button to shut down is."""
    person.ask("restart")
    kitchen.wait("the card there", lambda now: pink_button(now) is not None)
    see_the_same(person, kitchen)
    button = pink_button(kitchen.look())
    assert button is not None
    return button


def pink_button(picture: Picture) -> tuple[int, int, int, int] | None:
    """The one that agrees, in a card in the middle: left, top, right and bottom. It is as
    bright as text while the pointer is above it, but no letter is as wide,
    and the line around the selected button is not as high."""
    found = []
    for y in range(picture.height // 2 - 150, picture.height // 2 + 150):
        row = range(picture.width // 2 - 220, picture.width // 2 + 220, 4)
        colors = [picture.color(x, y) for x in row]
        for at in range(len(row) - WIDE + 1):
            is_wide = len(set(colors[at : at + WIDE])) == 1
            if not is_wide or colors[at] not in (PINK, TEXT):
                continue
            if picture.color(row[at + WIDE // 2], y + HIGH) == colors[at]:
                found.append((row[at], y, row[at + WIDE - 1]))
    if not found:
        return None
    lefts, rows, rights = zip(*found, strict=True)
    return min(lefts), min(rows), max(rights), max(rows)


def middle_of(button: tuple[int, int, int, int]) -> tuple[int, int]:
    """There, the pointer covers no edge of the button, so `pink_button` still measures the
    same."""
    left, top, right, bottom = button
    return (left + right) // 2, (top + bottom) // 2


def shows_setup(picture: Picture) -> bool:
    """The open section is as high as the screen, and only the frame is above it."""
    return picture.color(picture.width // 2, 2 * FRAME) == RAISED


def in_view(place: tuple[int, int]) -> tuple[int, int]:
    """Where a point of the other screen is on the screen of the person. The picture keeps
    its shape, so there is nothing at its left and right."""
    width = VIEW[1] * SCREEN[0] // SCREEN[1]
    left = (VIEW[0] - width) // 2
    x, y = place
    return (
        left + (2 * x + 1) * width // (2 * SCREEN[0]),
        HEADER + (2 * y + 1) * VIEW[1] // (2 * SCREEN[1]),
    )


def point(person: Person, place: tuple[int, int]) -> None:
    """The mouse goes to this point of the other screen."""
    person.move(*in_view(place))
    person.look()


def click(person: Person, place: tuple[int, int]) -> None:
    point(person, place)
    person.guest.hold(True)
    person.guest.hold(False)
