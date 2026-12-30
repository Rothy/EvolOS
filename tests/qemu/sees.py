"""One computer in a home sees the screen of another one, and a person there says yes, no
and stop. See docs/adr/0073-operate-another-evolos.md

The keys are also in views/chat/src/remote/whole_tests/sees.rs, which needs no QEMU."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from build import compile_cell
from fake_network import FakeNetwork
from hanging import COLORS
from no_screen import NO_SCREEN
from qemu import Guest
from remote import check, connects_by_itself, open_page, replace
from units import (
    CHOICE_SAVED,
    finish_first_start,
    let_in,
    neighbor,
    second_stick,
    start_unit,
    to_the_chat,
)

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# A whole screen has up to 200 KB.
PICTURE_TIMEOUT = 120
SLOW = 20_000
FAR = 0.2
ACCEPTED = "remote: See was accepted"
ASKED = "remote: the chat gets a question"
BEGINS = "remote: begins: See"
FIRST_PICTURE = "the first picture is here"
OVER = "remote: over: StoppedThere"
STOPPED = "a person stopped it here"
IS_ALONE = "[display] shows this screen to nobody any more"
# The view begins below the header, and ends where the strip at the bottom begins.
HEADER = 56
END = 1080 - HEADER - 56
# In services/display/src/sign.rs: a frame, and a tab in the upper right corner.
FRAME, TAB_WIDTH, TAB_HEIGHT = 4, 68, 28
SIGN = b"\xf2\xc1\x4e"
AT_THE_FRAME = (1, 500)
# The pointers of both lie in the middle, and that is not the same place in the picture.
POINTERS = (930, 460, 1010, 590)
# Around the field for a message, while the whole other screen is in the view. The clock
# is not in it.
FIELD = (640, 900, 1280, 1020)


def see_another_computer(guest: Guest, person: Person, network: FakeNetwork) -> None:
    folder, image = second_stick(person)
    chat = (person.shot.parent / "stick" / "EVOLOS" / "CHAT.ELF").read_bytes()
    stuck = compile_cell("stuck").read_bytes().ljust(len(chat), b"\0")
    with neighbor(image, folder, network.neighbor) as second:
        kitchen = type(person)(second, folder)
        finish_first_start(person, kitchen)
        start_unit(person)
        person.press("tab")
        person.press("ret")  # The unit
        let_in(person, kitchen, always=True)

        choose(kitchen, ["shift-tab", "shift-tab", "ret", "tab", "tab", "tab", "ret"])  # Ask here
        open_page(person, 3, failed="0")
        ask_there(person, kitchen)
        stop_there(person, kitchen)
        come_back(person, kitchen)
        over_a_slow_line(person, kitchen, network)
        outputs = [second.output]

        # Nobody can use the chat there, and the stop works all the same.
        log = len(guest.output)
        second.stop()
        guest.expect("remote: over: Line", REPLY_TIMEOUT, log)
        replace(image, chat, stuck)
        second.cut_power(has_stick=True)
        stop_without_chat(person, second)
        outputs.append(second.output)
        second.stop()
        replace(image, stuck, chat)

    network.neighbor.more = NO_SCREEN
    with neighbor(image, folder, network.neighbor) as second:
        see_without_screen(person, second)
        outputs += [second.output, guest.output]
    check(outputs, [network, network.neighbor])


def ask_there(person: Person, kitchen: Person) -> None:
    """Enter can be meant for something else, so alone it says no."""
    log = len(kitchen.guest.output)
    press(person, "tab", "ret")
    asked = kitchen.guest.expect(ASKED, REPLY_TIMEOUT, log)
    kitchen.look()
    kitchen.press("ret")
    asked = kitchen.guest.expect("remote: refused: No", REPLY_TIMEOUT, asked)
    assert BEGINS not in kitchen.guest.output
    person.look()

    here = len(person.guest.output)
    press(person, "tab", "ret")
    asked = kitchen.guest.expect(ASKED, REPLY_TIMEOUT, asked)
    kitchen.look()
    press(kitchen, "tab", "ret")  # Yes, this time
    kitchen.guest.expect(BEGINS, REPLY_TIMEOUT, asked)
    in_real_size(person, here)
    assert_shown(person, kitchen)

    # Whatever happens there is here as well.
    to_the_chat(kitchen)
    assert_same(person, kitchen)
    kitchen.ask("show cells")
    kitchen.look()
    assert_same(person, kitchen)
    kitchen.press("esc")
    assert_same(person, kitchen)


def stop_there(person: Person, kitchen: Person) -> None:
    stop(person, kitchen.guest)
    kitchen.wait("no frame", lambda now: now.color(*AT_THE_FRAME) != SIGN)
    kitchen.look()
    before = person.look()
    kitchen.press("x")
    kitchen.press("backspace")
    kitchen.ask("show unit")
    assert person.look() == before, "nothing new comes after a stop"


def come_back(person: Person, kitchen: Person) -> None:
    """Always means always, also right after a stop."""
    choose(kitchen, ["shift-tab", "ret", "tab", "tab", "ret"])
    to_the_chat(kitchen)
    questions = kitchen.guest.output.count(ASKED)
    connect_again(person)
    assert_shown(person, kitchen)
    stop(person, kitchen.guest)
    kitchen.look()
    connect_again(person)
    assert_shown(person, kitchen)
    assert kitchen.guest.output.count(ASKED) == questions, "nobody is asked"


def over_a_slow_line(person: Person, kitchen: Person, network: FakeNetwork) -> None:
    ends = person.guest.output.count("remote: over: ")
    network.be_slow(SLOW, FAR)
    kitchen.ask("show unit")
    kitchen.look()
    assert_same(person, kitchen)
    to_the_chat(kitchen)
    assert_same(person, kitchen)
    assert person.guest.output.count("remote: over: ") == ends, "slow is no reason to end"
    stop(person, kitchen.guest)
    kitchen.look()
    connect_again(person)
    assert_shown(person, kitchen)
    network.be_fast()


def stop_without_chat(person: Person, second: Guest) -> None:
    second.expect("[chat] stuck: hangs from now on", BOOT_TIMEOUT)
    second.expect("connected: 1, up to date: 1", BOOT_TIMEOUT)
    second.expect("[network] members can call: true", REPLY_TIMEOUT)
    connect_again(person)
    # The chat there can have started again meanwhile.
    person.wait("the screen there", lambda now: now.color(480, 270) in COLORS)
    stop(person, second)
    assert second.is_running()


def see_without_screen(person: Person, second: Guest) -> None:
    """Such a computer draws all the same, and only this one can show it."""
    second.expect("no screen, drawing into memory", BOOT_TIMEOUT)
    second.expect("MODEL.GGU is missing", BOOT_TIMEOUT)
    second.expect("connected: 1, up to date: 1", BOOT_TIMEOUT)
    second.expect("[network] members can call: true", REPLY_TIMEOUT)
    log = len(person.guest.output)
    person.look()
    press(person, "tab", "ret")
    person.guest.expect(FIRST_PICTURE, PICTURE_TIMEOUT, log)
    empty = person.look().part(*FIELD)
    second.key("x")
    person.wait("the letter from there", lambda now: now.part(*FIELD) != empty)
    second.key("backspace")
    person.wait("the empty field there", lambda now: now.part(*FIELD) == empty)

    # The same keys lead back here, because nobody sees this screen.
    person.press("ctrl-esc")
    over = second.expect("remote: over: Closed", REPLY_TIMEOUT)
    second.expect(IS_ALONE, REPLY_TIMEOUT)
    assert STOPPED not in second.output[:over]
    sent = second.expect("[remote] sent ", REPLY_TIMEOUT)
    second.expect(" KB", REPLY_TIMEOUT, sent)


def press(person: Person, *keys: str) -> None:
    for key in keys:
        person.press(key)


def choose(person: Person, keys: list[str]) -> None:
    """What the others may do here, in the unit. The button to leave it is selected
    there. Both show the unit at the end."""
    log = len(person.guest.output)
    person.look()
    press(person, "shift-tab", "ret")
    person.look()
    press(person, *keys)
    person.guest.expect(CHOICE_SAVED, REPLY_TIMEOUT, log)
    person.look()


def connect_again(person: Person) -> None:
    log = len(person.guest.output)
    person.look()
    press(person, "tab", "ret")
    in_real_size(person, log)


def in_real_size(person: Person, log: int) -> None:
    """The view is a little smaller than the other screen, and the button for it is the
    last one in the header."""
    person.guest.expect(ACCEPTED, REPLY_TIMEOUT, log)
    person.guest.expect(FIRST_PICTURE, PICTURE_TIMEOUT, log)
    person.look()
    press(person, "shift-tab", "ret")


def stop(person: Person, there: Guest) -> None:
    """At the other computer, and both know it then."""
    log, here = len(there.output), len(person.guest.output)
    there.key("ctrl-esc")
    for line in (STOPPED, OVER, IS_ALONE):
        there.expect(line, REPLY_TIMEOUT, log)
    person.guest.expect(OVER, REPLY_TIMEOUT, here)


def assert_shown(person: Person, kitchen: Person) -> None:
    """A sign says so there, and the picture is without it."""
    assert kitchen.look().color(*AT_THE_FRAME) == SIGN
    assert_same(person, kitchen)
    x, y = AT_THE_FRAME
    assert person.glance().color(x, HEADER + y) != SIGN


def assert_same(person: Person, kitchen: Person) -> None:
    """Point for point. Each change needs a moment for its way."""
    deadline = time.monotonic() + PICTURE_TIMEOUT
    while inside(kitchen.glance(), 0) != inside(person.glance(), HEADER):
        assert time.monotonic() < deadline, "both show the same"


def inside(picture: Picture, top: int) -> list[bytes]:
    """What of the other screen is in the view, without its sign and the pointers."""
    left, high, right, low = POINTERS
    end = picture.width - FRAME
    parts = [
        (FRAME, FRAME, picture.width - TAB_WIDTH, TAB_HEIGHT),
        (FRAME, TAB_HEIGHT, end, high),
        (FRAME, high, left, low),
        (right, high, end, low),
        (FRAME, low, end, END),
    ]
    return [picture.part(x, top + y, to_x, top + to_y) for x, y, to_x, to_y in parts]
