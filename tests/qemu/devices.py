"""A person pairs devices with EvolOS Embedded, changes their setup, updates and
switches them."""

from __future__ import annotations

import subprocess
import time
from collections.abc import Callable
from pathlib import Path
from typing import TYPE_CHECKING

from build import ROOT, find_cargo, host_target
from fake_device import ADDRESS as DEVICE
from fake_device import ADDRESS_6 as DEVICE_6
from fake_device import LIGHT, FakeDevice
from fake_device import PORT as DEVICE_PORT
from fake_network import FakeNetwork
from fat32 import read_saved, write_image
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person, Picture

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
FAILED = ROOT / "target" / "boot-test-failed.png"
# For the chip of the fake device.
NEW_FIRMWARE = "FAKE.EFW"
# What a person calls the devices of the network.
NAMES = ("Balcony", "Hall", "Cellar")
# Every card for a new device covers this point. The mouse pointer rests beside it, in the middle
# of the screen, and would hide a point there.
MIDDLE = (950, 540)
# Seconds after its picture in which nobody can agree to it. A slow guest needs more.
TOO_EARLY = 1.0


def use_device(guest: Guest, person: Person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, switch_light)


def install_firmware(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """The signed file lies on the stick, and a person installs it."""
    file = person.shot.parent / "stick" / "EVOLOS" / NEW_FIRMWARE
    file.write_bytes(network.device.pack("0.8.0"))
    start_paired(guest, person, network, update_device)


def start_paired(
    guest: Guest, person: Person, network: FakeNetwork, then: Callable, has_keys: bool = False
) -> None:
    """Pairs like tools/pair.py: with the files of a stick that was used once."""
    guest.expect("[devices] found 0 devices", BOOT_TIMEOUT)
    if has_keys:
        person.continue_without_keys()
    person.finish_setup()
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT)
    person.shut_down()
    guest.stop()

    folder = person.shot.parent
    image, saved = folder / "stick.img", folder / "kept" / "SAVED"
    assert read_saved(image, saved)
    own = pair(saved)
    # As pairing over USB does it: the device takes what this EvolOS signs.
    publisher = pair(saved, "publisher")
    for name, device in zip(NAMES, network.all_devices):
        device.trust(publisher)
        assert "Added" in pair(saved, name, device.key, f"{device.address}:{DEVICE_PORT}")
    write_image(folder / "stick", image, saved)
    guest = Guest(image, folder, devices=network.devices(), keeps=True)
    try:
        then(guest, type(person)(guest, folder), network.device, own)
    except Exception:
        print(guest.output[-6000:])
        if guest.is_running():
            guest.screenshot(FAILED)
        raise
    finally:
        guest.stop()


def pair(saved: Path, *arguments: str) -> str:
    cargo = [find_cargo(), "run", "--quiet", "--locked", "--target", host_target()]
    command = [*cargo, "--package", "evolos-devices", "--example", "pair", "--"]
    file = str(saved / "DEVICES.DAT")
    return subprocess.run([*command, file, *arguments], cwd=ROOT, check=True, capture_output=True, encoding="utf-8").stdout.strip()


def open_page(person: Person, part: str) -> None:
    """Opens the page of the device with this part in its name. All parts have the
    same length, because the last one is still in the search."""
    before = person.look()
    person.ask("show devices")
    person.wait("the devices", lambda now: now != before)
    person.look()
    person.press("tab")
    for _ in part:
        person.guest.key("backspace")
    person.ask(part)  # Finds it and opens it.
    person.look()


def accept_functions(person: Person) -> None:
    """On the page of a device, as it opens."""
    for _ in ["All devices", "Use these functions"]:
        person.press("tab")
    person.press("ret")
    person.look()


def close_page(person: Person) -> None:
    """Back to the list, and to the chat."""
    for _ in range(2):
        person.guest.key("esc")
        person.look()


def update_device(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    guest.expect("[devices] found 1 devices", BOOT_TIMEOUT)
    person.wait_for_chat()
    device.own(own, "observe,control,develop")
    person.wait("a visit", lambda _: device.visits > 0)
    before = person.look()
    person.ask("update balcony")
    person.wait("the page of the device", lambda now: now != before)
    person.look()
    accept_functions(person)
    # Without the right to change the setup, nothing can be installed.
    for _ in ["All devices", "Tags", "parts", LIGHT, "Observe", "Control", "Change the setup"]:
        person.press("tab")
    person.press("ret")
    person.look()
    assert device.firmware() == "0.7.0", "nobody agreed yet"
    for _ in ["Change the name", "Change the Wi-Fi", "Never", "When I say so", "By itself", "Install"]:
        person.press("tab")
    person.press("ret")
    person.look()
    person.wait("the new firmware", lambda _: device.firmware() == "0.8.0")
    before, visits = person.look(), device.visits
    person.wait("a visit after the restart", lambda _: device.visits > visits)
    person.wait("the new version on the page", lambda now: now != before)
    person.look()
    # Back to the list, and to the chat.
    for _ in range(2):
        person.press("esc")
    person.shut_down()


def switch_light(guest: Guest, person: Person, device: FakeDevice, own: str) -> None:
    guest.expect("[devices] found 1 devices", BOOT_TIMEOUT)
    # The device does not know this EvolOS yet, so it tells nothing.
    person.wait_for_chat()
    person.look()
    assert device.visits == 0
    device.own(own, "observe,control,develop")
    person.wait("a visit", lambda _: device.visits > 0)

    # Until a person has seen the functions and gives the right, nothing happens.
    open_page(person, "balc")
    accept_functions(person)
    for _ in ["All devices", "Tags", "parts", LIGHT, "Observe", "Control"]:
        person.press("tab")
    person.press("ret")
    person.look()
    connect_fan(person, device)
    close_page(person)

    log = len(guest.output)
    person.ask(f"turn on the {LIGHT}")
    person.look()
    assert not device.light_is_on(), "nobody agreed yet"
    person.use_card(1)
    guest.expect("[devices] measured on", REPLY_TIMEOUT, log)
    assert device.light_is_on()
    person.shut_down()


def connect_fan(person: Person, device: FakeDevice) -> None:
    """Changes the setup of the device on its page."""
    person.press("tab")
    person.press("ret")  # Change the setup
    person.look()
    for _ in ["Control", "Observe", "Use something of another device", "Add a connection"]:
        person.press("shift-tab")
    person.press("ret")
    person.look()
    person.type("fan")
    for _ in ["Switch", "Contact", "I2C bus", "Pin"]:
        person.press("tab")
    person.type("5")
    assert not device.is_used(5)
    person.press("ret")
    person.wait("the fan at its pin", lambda _: device.is_used(5))
    person.look()


def wait_for_card(person: Person, before: Picture) -> None:
    """The one for a new device, above the list as it was before. It drops what comes too
    early."""
    x, y = MIDDLE
    person.wait("the card", lambda now: now.color(x, y) != before.color(x, y))
    person.look()
    time.sleep(TOO_EARLY)


def pair_over_usb(guest: Guest, person: Person, network: FakeNetwork) -> None:
    """Only the port is known at first. After pairing, the cable carries nothing more."""
    log = guest.expect("waits for a person", BOOT_TIMEOUT)
    person.finish_setup()
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT)
    before = person.look()
    person.ask("show devices")
    person.wait("the devices", lambda now: now != before)
    before = person.look()
    person.press("tab")
    person.press("ret")  # Find out
    guest.expect(": EvolOS Embedded", REPLY_TIMEOUT, log)
    wait_for_card(person, before)
    person.press("esc")
    person.look()
    # The list brings the card back.
    person.press("tab")
    person.press("ret")  # Pair
    wait_for_card(person, before)
    person.type("home")
    person.press("ret")
    person.type("a long password")
    assert network.device.visits == 0
    person.press("ret")
    guest.expect("[devices] paired a device", REPLY_TIMEOUT, log)
    person.wait("a visit over the network", lambda _: network.device.visits > 0)
    assert (DEVICE_6, DEVICE_PORT) in network.targets, "it uses IPv6"
    assert (DEVICE, DEVICE_PORT) not in network.targets, "and needs no IPv4"
    person.look()
    person.guest.key("esc")
    person.look()
    person.guest.key("esc")
    person.look()
    person.ask("start a unit")
    person.look()
    log = len(guest.output)
    person.type("home")
    person.press("ret")
    guest.expect("[storage] saved the list of devices", REPLY_TIMEOUT, log)
    person.look()
    person.guest.key("esc")
    person.look()
    person.shut_down()
