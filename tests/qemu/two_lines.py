"""A PC with two network cards uses both, and never connects them to each other."""

from __future__ import annotations

import struct
import tempfile
import time
from collections import Counter
from pathlib import Path
from typing import TYPE_CHECKING

from fake_models import ADDRESS as SERVER
from fake_models import PORT, ModelServer
from fake_network import ANSWER, ARP, BROADCAST, IPV4, IPV6, FakeNetwork
from frames import ICMP_6, UDP, checksum, ipv4, ipv6, packed, udp
from qemu import Guest

if TYPE_CHECKING:
    from boot_test import Person

BOOT_TIMEOUT = 300
REPLY_TIMEOUT = 60
# A line has to work for a while before it is preferred again.
CALM, SOON = 40, 5
# Long enough for an answer that must not come.
SILENCE = 2
ICMP = 1
STRANGER = b"\x52\x55\x00\x00\x00\x99"
# In every frame that must stay on its line.
MARK = b"this must not leave its line"
ALL_UNITS, UNITS_PORT = "224.0.0.251", 5353


class TwoLines:
    """The card of Intel has the faster cable."""

    def __init__(self, is_one_network: bool = False):
        self.fast = FakeNetwork("e1000e", name="fast", number=76 if is_one_network else 77)
        self.fast.guest_mac = "52:54:00:12:34:57"
        self.slow = FakeNetwork(
            "virtio-net-pci,speed=100,duplex=full",
            name="slow",
            server=None if is_one_network else ModelServer(["- far"]),
            neighbor=self.fast if is_one_network else None,
        )
        self.lines = (self.fast, self.slow)
        self.folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)

    def devices(self) -> tuple[str, ...]:
        parts: list[str] = []
        for line in self.lines:
            file = self._file(line).as_posix()
            parts += line.devices()
            parts += ("-object", f"filter-dump,id=dump-{line.name},netdev={line.name},file={file}")
        return tuple(parts)

    def _file(self, line: FakeNetwork) -> Path:
        return Path(self.folder.name) / f"{line.name}.pcap"

    def frames(self, line: FakeNetwork) -> list[bytes]:
        """All that QEMU saw on this line, in both directions."""
        content, at, frames = self._file(line).read_bytes(), 24, []
        while at + 16 <= len(content):
            size = struct.unpack("=I", content[at + 8 : at + 12])[0]
            frames.append(content[at + 16 : at + 16 + size])
            at += 16 + size
        return frames

    def stop(self) -> None:
        for line in self.lines:
            line.stop()
        self.folder.cleanup()


def card(line: FakeNetwork) -> bytes:
    return bytes.fromhex(line.guest_mac.replace(":", ""))


def called(line: FakeNetwork) -> str:
    return f"line {line.guest_mac[-5:]}"


def stranger(line: FakeNetwork) -> bytes:
    """An address in the network of this line."""
    return packed(line.router)[:3] + b"\x63"


def send(line: FakeNetwork, to: bytes, kind: int, packet: bytes) -> None:
    line._send(to + STRANGER + struct.pack("!H", kind) + packet)


def tempt(line: FakeNetwork, other: FakeNetwork) -> int:
    """Sends what a bridge, a router or an echo would pass on. Returns how many frames."""
    here, note = stranger(line), udp(5000, 5000, MARK)
    everybody = b"\xff\x02" + bytes(13) + b"\x01"
    unknown = struct.pack("!BBHI", 200, 0, 0, 0) + MARK
    frames = [
        (BROADCAST, IPV4, ipv4(UDP, here, b"\xff" * 4, note)),
        (card(other), IPV4, ipv4(UDP, here, packed(other.assigned), note)),
        (
            b"\x01\x00\x5e\x00\x00\xfb",
            IPV4,
            ipv4(UDP, here, packed(ALL_UNITS), udp(UNITS_PORT, UNITS_PORT, bytes(12) + MARK)),
        ),
        (
            b"\x33\x33\x00\x00\x00\x01",
            IPV6,
            ipv6(ICMP_6, b"\xfe\x80" + bytes(13) + b"\x99", everybody, unknown),
        ),
        *(
            (card(line), IPV4, ipv4(UDP, here, packed(target), note))
            for target in (other.assigned, SERVER, ANSWER)
        ),
    ]
    for frame in frames:
        send(line, *frame)
    return len(frames)


def ask_for(line: FakeNetwork, address: str) -> None:
    """Asks everybody on the line who has this address."""
    question = b"\x00\x01\x08\x00\x06\x04\x00\x01" + STRANGER + stranger(line)
    send(line, BROADCAST, ARP, question + bytes(6) + packed(address))


def ping(line: FakeNetwork, address: str) -> None:
    """Sends it to the card of this line, whoever has the address."""
    content = struct.pack("!BBHHH", 8, 0, 0, 7, 7) + b"ping"
    content = content[:2] + struct.pack("!H", checksum(content)) + content[4:]
    send(line, card(line), IPV4, ipv4(ICMP, stranger(line), packed(address), content))


def owners(frames: list[bytes], address: str) -> set[bytes]:
    """Which cards said that they have it."""
    answers = (frame for frame in frames if frame[12:14] == b"\x08\x06" and frame[21] == 2)
    return {frame[22:28] for frame in answers if frame[28:32] == packed(address)}


def answered(frames: list[bytes]) -> set[tuple[bytes, bytes]]:
    """Which card answered a ping for which address."""
    pings = (frame for frame in frames if frame[12:14] == b"\x08\x00" and frame[23] == ICMP)
    return {(frame[6:12], frame[26:30]) for frame in pings if frame[34] == 0}


def bare(frame: bytes) -> bytes:
    """QEMU makes a short frame longer when it arrives."""
    return frame.rstrip(b"\0")


def check_network(guest: Guest, person: Person, line: FakeNetwork, other: FakeNetwork) -> None:
    """A new connection into the internet has to take this line."""
    before, log = (len(line.github.names), len(other.github.names)), len(guest.output)
    person.ask("check network")
    guest.expect("[fetcher] Identity", REPLY_TIMEOUT, log)
    assert (len(line.github.names), len(other.github.names)) == (before[0] + 1, before[1])
    person.look()
    person.close_setup()


def start(guest: Guest, person: Person, lines: TwoLines) -> None:
    for line in lines.lines:
        guest.expect(f"{called(line)}: Online", BOOT_TIMEOUT)
    person.finish_setup()
    guest.expect("[clock] time from the network", REPLY_TIMEOUT)
    check_network(guest, person, *lines.lines)


def pull_cables(guest: Guest, person: Person, lines: TwoLines) -> None:
    """New connections take the other line at once, and go back only when all is calm."""
    fast, slow = lines.lines
    log = len(guest.output)
    guest.do("set_link fast off")
    log = guest.expect(f"new connections prefer {called(slow)}", REPLY_TIMEOUT, log)
    check_network(guest, person, slow, fast)
    guest.do("set_link fast on")
    log = guest.expect(f"{called(fast)}: Online", REPLY_TIMEOUT, log)
    since = time.monotonic()
    guest.expect(f"new connections prefer {called(fast)}", CALM, log)
    assert time.monotonic() - since > SOON, "it goes back at once"
    check_network(guest, person, fast, slow)

    guest.do("set_link slow off")
    log = guest.expect(f"{called(slow)}: NoCable", REPLY_TIMEOUT, log)
    check_network(guest, person, fast, slow)
    guest.do("set_link slow on")
    guest.expect(f"{called(slow)}: Online", REPLY_TIMEOUT, log)


def check_frames(lines: TwoLines) -> None:
    """Each line keeps what arrives there, and speaks only for itself."""
    pairs = (lines.lines, lines.lines[::-1])
    sent = {}
    for line, other in pairs:
        sent[line.name] = tempt(line, other)
        for address in (line.assigned, other.assigned):
            ask_for(line, address)
            ping(line, address)
    time.sleep(SILENCE)
    for line, other in pairs:
        frames = lines.frames(line)
        marked = [frame for frame in frames if MARK in frame]
        assert len(marked) == sent[line.name], f"{line.name}: {len(marked)}"
        assert {frame[6:12] for frame in marked} == {STRANGER}
        assert owners(frames, line.assigned) == {card(line)}
        assert owners(frames, other.assigned) <= {card(other)}
        pongs = answered(frames)
        assert (card(line), packed(line.assigned)) in pongs
        assert pongs <= {(card(one), packed(one.assigned)) for one in lines.lines}
        # Only the cable between them may bring something from the other card.
        heard = Counter(bare(frame) for frame in frames if frame[6:12] == card(other))
        assert not heard - Counter(map(bare, other.passed))
        assert line.senders <= {"0.0.0.0", line.assigned}, line.senders


def in_two_networks(guest: Guest, person: Person, lines: TwoLines) -> None:
    fast, slow = lines.lines
    start(guest, person, lines)

    log = len(guest.output)
    person.ask("find models")
    guest.expect(f"found a server at {SERVER}", REPLY_TIMEOUT, log)
    assert (SERVER, PORT) in slow.targets and (SERVER, PORT) not in fast.targets
    person.look()
    person.close_setup()

    pull_cables(guest, person, lines)
    # The cable is in, but the router has lost the internet.
    fast.has_internet = False
    check_network(guest, person, slow, fast)
    fast.has_internet = True
    check_frames(lines)


def in_one_network(guest: Guest, person: Person, lines: TwoLines) -> None:
    """Both cards hear each other, so whatever one repeats would go around forever."""
    start(guest, person, lines)
    pull_cables(guest, person, lines)
    check_frames(lines)
