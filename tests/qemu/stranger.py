"""Somebody in the network who calls a guest and does not belong to its unit."""

import os
import struct
import time

from frames import ACK, FIN, RST, SYN, TCP, ipv4, packed, tcp

ADDRESS = "192.168.76.99"
UNIT_PORT = 48631
# In sdk/secure: the first message of somebody who proves who it is.
FIRST = 96
# What a member of a unit can begin with: joining, following and a direct call.
BEGINNINGS = (1, 2, 3)
PATIENCE = 30


class Stranger:
    """A part of TCP that only calls. It takes the place of a server in a `FakeNetwork`."""

    address = ADDRESS
    mac = b"\x52\x55\x00\x00\x00\x63"
    sent = sent_again = 0

    def __init__(self, target: str):
        self.target = target
        self.is_on = True
        self.port = 40000
        # Until the guest confirms it: flags, data and the number after it.
        self.waiting: tuple[int, bytes, int] | None = None
        self.heard = b""
        self.was_let_in = self.is_over = False

    def call(self, data: bytes) -> None:
        self.port += 1
        self.data = data
        self.sequence, self.expected = 1000, 0
        self.heard = b""
        self.was_let_in = self.is_over = False
        self.waiting = (SYN, b"", 1001)

    def _packet(self, flags: int, data: bytes = b"") -> bytes:
        ends, numbers = (packed(self.address), packed(self.target)), (self.sequence, self.expected)
        return ipv4(TCP, *ends, tcp(*ends, (self.port, UNIT_PORT), numbers, flags, data))

    def late(self) -> list[bytes]:
        """Also the first packet goes this way."""
        waiting = self.waiting
        return [self._packet(*waiting[:2])] if waiting else []

    def receive(self, packet: bytes) -> list[bytes]:
        content = packet[20 : int.from_bytes(packet[2:4])]
        if packet[9] != TCP or int.from_bytes(content[2:4]) != self.port:
            return []
        sequence, confirmed = struct.unpack("!II", content[4:12])
        flags, data = content[13], content[(content[12] >> 4) * 4 :]
        if flags & RST:
            self.waiting, self.is_over = None, True
            return []
        if self.waiting and confirmed >= self.waiting[2]:
            self.sequence, self.waiting = self.waiting[2], None
        if flags & SYN:
            if self.was_let_in:
                return [self._packet(ACK)]
            self.was_let_in, self.expected = True, sequence + 1
            self.waiting = (ACK, self.data, self.sequence + len(self.data))
            return self.late()
        if sequence != self.expected or not (data or flags & FIN):
            return []
        self.heard += data
        self.expected += len(data) + bool(flags & FIN)
        self.is_over |= bool(flags & FIN)
        return [self._packet(ACK)]


def gets_no_answer(network) -> None:
    """The guest in this network hears it out and says nothing."""
    stranger = Stranger(network.assigned)
    # Another thread goes through the old one.
    network.others = network.others | {packed(ADDRESS): stranger}
    for beginning in BEGINNINGS:
        message = bytes([beginning]) + os.urandom(FIRST)
        stranger.call(struct.pack("!H", len(message)) + message)
        deadline = time.monotonic() + PATIENCE
        while not stranger.is_over:
            assert time.monotonic() < deadline, "the guest never ends the connection"
            time.sleep(0.05)
        assert stranger.was_let_in, "members of the unit can call"
        assert stranger.heard == b"", stranger.heard
    stranger.is_on = False
