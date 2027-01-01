"""A person writes what shall happen by itself. The light goes on at that time and off
again, it also follows a window, and what should happen once goes away afterwards. The
clock comes from the network, and no model runs."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from automation import SAVED, allow_control, say_harmless
from build import ROOT
from devices import start_paired
from fake_device import LIGHT, FakeDevice
from fake_network import FakeNetwork
from fake_time import AHEAD
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# A contact is read about every ten seconds here, and a visit can come in between.
CONTACT_TIMEOUT = 90
MINUTE = 60
# Comes with each plan that somebody saved. SAVED says nothing about that: a light that
# was switched is saved too, up to ten seconds later.
COUNTED = "[automate] nets:"
# Until the person has written the sentence and saved it.
TIME_TO_WRITE = 100


def carry_out(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, make_automations)


def make_automations(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    guest.expect("[automate] things: 0, ready", BOOT_TIMEOUT)
    allow_control(person, device, own, ("parts", LIGHT, "window"))
    guest.expect("[automate] things: 2, ready", REPLY_TIMEOUT)

    say_harmless(person, ("parts", "window"))
    starts = next_minute(TIME_TO_WRITE)
    log = len(guest.output)
    propose(person, f"turn the {LIGHT} on for 1 minute at {clock(starts)}")
    assert not device.light_is_on() and COUNTED not in guest.output[log:], "nobody agreed yet"
    save(guest, person, 1)
    assert "chat gets a question" not in guest.output[log:]
    wait_until(starts - 5)
    assert not device.light_is_on(), "it is too early"
    guest.expect("[automate] plan 1 turns on: 1", 30, log)
    guest.expect("[automate] measured on", REPLY_TIMEOUT, log)
    assert device.light_is_on() and time.time() + AHEAD >= starts - 1
    person.look()
    guest.expect("[automate] plan 1 turns off: 1", 2 * MINUTE, log)
    guest.expect("[automate] measured off", REPLY_TIMEOUT, log)
    assert not device.light_is_on()
    person.press("esc")

    # It is still there after the cell began anew, and does nothing for a time that is over.
    log = len(guest.output)
    person.open_cells()
    person.restart_cell("automate")
    guest.expect("[automate] nets: 1, plans: 1", REPLY_TIMEOUT, log)
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_panel())
    follow_window(guest, person)
    log = len(guest.output)
    device.move_window(is_open=True)
    guest.expect("[automate] plan 2 turns on: 1", CONTACT_TIMEOUT, log)
    guest.expect("[automate] measured on", REPLY_TIMEOUT, log)
    assert device.light_is_on() and "plan 1" not in guest.output[log:]
    person.look()
    person.press("esc")

    # The way back is written, also without a model.
    propose(person, f"When the window closes, turn the {LIGHT} off")
    save(guest, person, 3)
    assert device.light_is_on(), "the window is still open"
    log = len(guest.output)
    device.move_window(is_open=False)
    guest.expect("[automate] plan 3 turns off: 1", CONTACT_TIMEOUT, log)
    guest.expect("[automate] measured off", REPLY_TIMEOUT, log)
    assert not device.light_is_on()
    person.look()
    person.press("esc")

    # What should happen only once goes by itself once it has worked.
    propose(person, f"Turn the {LIGHT} on in 2 minutes")
    person.guest.screenshot(ROOT / "target" / "plans-once.png")
    save(guest, person, 4)
    log = len(guest.output)
    assert not device.light_is_on(), "it is too early"
    guest.expect("[automate] plan 4 turns on: 1", 4 * MINUTE, log)
    guest.expect("[automate] measured on", REPLY_TIMEOUT, log)
    guest.expect("[automate] nets: 1, plans: 3", REPLY_TIMEOUT, log)
    assert device.light_is_on()
    person.look()
    person.guest.screenshot(ROOT / "target" / "plans-once-done.png")
    person.press("esc")
    switch_off_what_is_on(guest, person)
    assert not device.light_is_on()
    keep_a_view(guest, person)

    # The sun sets where the clock is. Nobody waits for it here.
    chat = person.look()
    person.ask("set time zone to berlin")
    person.wait("the new time zone", lambda now: now != chat)
    propose(person, f"Turn the {LIGHT} on 30 minutes before sunset")
    person.guest.screenshot(ROOT / "target" / "plans-sunset.png")
    save(guest, person, 4)
    person.guest.screenshot(ROOT / "target" / "plans-sunset-saved.png")
    be_reminded(guest, person)
    person.shut_down()


def switch_off_what_is_on(guest: Guest, person: Person) -> None:
    """A sentence says how it is now, and the lamp is beside its room."""
    see_how_it_is(person)
    guest.screenshot(ROOT / "target" / "now-on.png")
    for _ in ["Close", "Things", "Back to the net", LIGHT]:
        person.press("shift-tab")
    log = len(guest.output)
    person.press("ret")
    guest.expect("[automate] measured off", REPLY_TIMEOUT, log)
    person.look()
    guest.screenshot(ROOT / "target" / "now-off.png")
    leave(person)


def keep_a_view(guest: Guest, person: Person) -> None:
    """Plain sentences change how it is shown, and it is still there after a restart."""
    see_how_it_is(person)
    log = len(guest.output)
    everything = person.look()
    person.ask("only the lamps, and larger")
    person.wait("only the lamps", lambda now: now != everything)
    person.look()
    guest.screenshot(ROOT / "target" / "now-lamps.png")
    assert "[automate] views" not in guest.output[log:], "nobody wants to keep it yet"
    person.ask("keep this as Hall")
    guest.expect("[automate] views: 1", REPLY_TIMEOUT, log)
    person.look()
    guest.screenshot(ROOT / "target" / "now-kept.png")
    person.press("esc")  # Out of the line where the sentence was
    person.press("esc")  # Back to everything
    leave(person)

    log = len(guest.output)
    person.open_cells()
    person.restart_cell("automate")
    guest.expect("[automate] nets: 1, plans: 3", REPLY_TIMEOUT, log)
    person.look()
    guest.screenshot(ROOT / "target" / "now-menu.png")
    guest.key("esc")
    person.wait("the chat", lambda now: not now.shows_panel())
    chat = person.look()
    person.ask("show hall")
    person.wait("the kept view", lambda now: now != chat)
    person.look()
    guest.screenshot(ROOT / "target" / "now-hall.png")
    show_nothing_else(guest, person)
    log = len(guest.output)
    chat = person.look()
    person.ask("show hall")
    person.wait("the kept view", lambda now: now != chat)
    person.look()
    person.ask("remove this view")
    guest.expect("[automate] views: 0", REPLY_TIMEOUT, log)
    person.press("esc")  # Out of the line where the sentence was
    person.press("esc")  # Back to everything
    leave(person)


def show_nothing_else(guest: Guest, person: Person) -> None:
    """Kiosk mode starts only by a click, also holds after a power cut, and ends with a yes."""
    before = person.look()
    person.ask("kiosk mode")
    person.wait("where it is shown", lambda now: now != before)
    person.look()
    guest.screenshot(ROOT / "target" / "kiosk-where.png")
    log = len(guest.output)
    for _ in ["Close", "Back to the view", "Kiosk mode"]:
        person.press("shift-tab")
    person.press("ret")
    person.look()
    guest.screenshot(ROOT / "target" / "kiosk-ask.png")
    assert " settings" not in guest.output[log:], "the person still reads what it means"
    person.press("ret")
    guest.expect(" settings", REPLY_TIMEOUT, log)
    person.look()
    guest.screenshot(ROOT / "target" / "kiosk.png")

    guest.cut_power(has_stick=True)
    guest.expect("[automate] nets: 1, plans: 3", BOOT_TIMEOUT)
    guest.expect("[automate] things: 2, ready", BOOT_TIMEOUT)
    time.sleep(5)
    alone = person.look()
    guest.screenshot(ROOT / "target" / "kiosk-restarted.png")
    for key in ("meta_l", "a", "slash", "esc"):
        guest.key(key)
    assert person.look() == alone, "no menu, no line and no way back"
    time.sleep(3)
    for _ in range(3):
        guest.key("esc")
    person.wait("the question at the way out", lambda now: now != alone)
    person.look()
    guest.screenshot(ROOT / "target" / "kiosk-end.png")
    person.press("up")
    guest.key("ret")
    person.wait_for_chat()


def see_how_it_is(person: Person) -> None:
    chat = person.look()
    person.ask("what is on")
    person.wait("how it is now", lambda now: now != chat)
    person.look()


def be_reminded(guest: Guest, person: Person) -> None:
    """Above the chat, until the person has seen it."""
    leave(person)
    propose(person, "Remind me in 2 minutes to look at the oven")
    guest.screenshot(ROOT / "target" / "plans-reminder.png")
    log = len(guest.output)
    save(guest, person, 5)
    chat = leave(person)
    guest.expect("[automate] plan 6 tells the person", 4 * MINUTE, log)
    person.wait("the reminder above the chat", lambda now: now != chat)
    person.look()
    guest.screenshot(ROOT / "target" / "plans-reminder-told.png")
    person.press("shift-tab")  # Got it, the last button
    person.press("ret")
    guest.expect("[automate] nets: 1, plans: 4", REPLY_TIMEOUT, log)
    person.wait("the chat without the reminder", lambda now: now == chat)


def leave(person: Person) -> Picture:
    """The first Escape only takes back what is chosen. Returns the chat, which has a clock."""
    person.press("esc")
    person.press("esc")
    person.wait("the chat", lambda now: now.shows_clock())
    return person.look()


def propose(person: Person, sentence: str) -> None:
    chat = person.look()
    person.ask(sentence)
    person.wait("the proposal in the net", lambda now: now != chat)
    person.look()


def follow_window(guest: Guest, person: Person) -> None:
    """Without a word: the person selects each part in the net. No mouse is needed."""
    chat = person.look()
    person.ask("show automation")
    person.wait("the net", lambda now: now != chat)
    person.look()
    for _ in ["Close", "Devices in this net", "Things", "Now", "New automation"]:
        person.press("shift-tab")
    person.press("ret")
    for _ in ["What it switches", "What it does", "A time", "A contact"]:
        person.press("tab")
    person.press("ret")
    for _ in ["A value", "window"]:
        person.press("tab")
    person.press("ret")
    person.look()
    for _ in ["What it does", "At any time", "Tell me", LIGHT]:
        person.press("tab")
    person.press("ret")
    person.look()
    log = len(guest.output)
    person.press("ret")  # Save
    expect_saved(guest, person, 2, log)


def save(guest: Guest, person: Person, count: int) -> None:
    log = len(guest.output)
    # A key that was meant for something else saves nothing.
    guest.key("ret")
    time.sleep(2)
    assert COUNTED not in guest.output[log:], "nobody agreed yet"
    person.press("tab")
    person.press("ret")
    expect_saved(guest, person, count, log)


def expect_saved(guest: Guest, person: Person, count: int, log: int) -> None:
    guest.expect(SAVED, REPLY_TIMEOUT, log)
    guest.expect(f"[automate] nets: 1, plans: {count}", REPLY_TIMEOUT, log)
    person.look()


def next_minute(after: int) -> int:
    """In seconds since 1970, on the clock of the guest, which is ahead of this PC."""
    return (int(time.time()) + AHEAD + after) // MINUTE * MINUTE + MINUTE


def clock(moment: int) -> str:
    return time.strftime("%H:%M", time.gmtime(moment))


def wait_until(moment: int) -> None:
    time.sleep(max(0, moment - AHEAD - time.time()))
