"""The part of TCP that a pretended server needs."""

import struct
import time
from collections import deque

from frames import ACK, FIN, RST, SYN, TCP, ipv4, packed, tcp

SEGMENT = 500
# On its way at the same time.
WINDOW = 8000
# So many equal confirmations, or so many seconds without a new one, mean that
# something got lost. After so many tries the guest is gone.
REPEATED = 3
PATIENCE = 0.5
TRIES = 10


class Connection:
    def __init__(self, sequence: int):
        self.expected = sequence + 1
        self.sent = 1000
        self.confirmed = 1000
        self.is_closed = False
        # What waits for room on the way.
        self.waiting = b""
        # What the guest did not confirm yet, each with the number of its end.
        self.on_way: deque[tuple[int, bytes]] = deque()
        self.window = b""
        self.repeated = 0
        self.tries = 0
        self.progress = time.monotonic()

    def confirm(self, number: int, window: bytes, is_empty: bool) -> list[bytes]:
        """Returns what got lost."""
        is_lost = False
        if number != self.confirmed:
            self.confirmed = number
            self.repeated = self.tries = 0
            self.progress = time.monotonic()
        elif is_empty and window == self.window:
            self.repeated += 1
            is_lost = self.repeated == REPEATED
        self.window = window
        while self.on_way and self.on_way[0][0] <= number:
            self.on_way.popleft()
        return self._again(1) if self.on_way and is_lost else []

    def late(self) -> list[bytes]:
        """Returns what the guest should have confirmed long ago."""
        if not self.on_way or time.monotonic() - self.progress < PATIENCE * 2**self.tries:
            return []
        if self.tries == TRIES:
            self.on_way.clear()
            return []
        self.tries += 1
        return self._again(len(self.on_way))

    def _again(self, count: int) -> list[bytes]:
        self.progress = time.monotonic()
        return [packet for _, packet in list(self.on_way)[:count]]


class FakeServer:
    """Answers on one port. The connection may be of a class with more in it."""

    connection = Connection

    def __init__(self, address: str, port: int):
        self.address = address
        self.port = port
        self.connections: dict[int, Connection] = {}
        # How many packets went out, and how many of them again.
        self.sent = 0
        self.sent_again = 0

    def late(self) -> list[bytes]:
        """Returns the packets that have to go out again."""
        packets = [packet for one in self.connections.values() for packet in one.late()]
        self.sent_again += len(packets)
        return packets

    def talk(self, connection: Connection, data: bytes) -> tuple[bytes, bool]:
        """Returns what to send, and whether to close the connection then."""
        raise NotImplementedError

    def receive(self, packet: bytes) -> list[bytes]:
        """Returns the packets that answer this one."""
        if packet[9] != TCP:
            return []
        content = packet[20 : int.from_bytes(packet[2:4])]
        port, own_port, sequence = struct.unpack("!HHI", content[:8])
        flags, data = content[13], content[(content[12] >> 4) * 4 :]
        guest = packet[12:16]

        def segment(connection: Connection, flags: int, data: bytes = b"") -> bytes:
            numbers = (connection.sent, connection.expected)
            whole = tcp(packed(self.address), guest, (own_port, port), numbers, flags, data)
            packet = ipv4(TCP, packed(self.address), guest, whole)
            if size := len(data) + bool(flags & (SYN | FIN)):
                if not connection.on_way:
                    connection.progress = time.monotonic()
                connection.sent += size
                connection.on_way.append((connection.sent, packet))
                self.sent += 1
            return packet

        if flags & SYN:
            connection = self.connection(sequence)
            if own_port != self.port:
                return [segment(connection, RST | ACK)]
            self.connections[port] = connection
            return [segment(connection, SYN | ACK)]
        connection = self.connections.get(port)
        if connection is None:
            return []
        if flags & RST:
            del self.connections[port]
            return []
        lost = []
        if flags & ACK:
            is_empty = not (data or flags & FIN)
            lost = connection.confirm(int.from_bytes(content[8:12]), content[14:16], is_empty)
            self.sent_again += len(lost)

        def more() -> list[bytes]:
            answers = lost
            while connection.waiting and connection.sent - connection.confirmed < WINDOW:
                part, connection.waiting = connection.waiting[:SEGMENT], connection.waiting[SEGMENT:]
                answers.append(segment(connection, ACK, part))
                if connection.is_closed and not connection.waiting:
                    answers.append(segment(connection, FIN | ACK))
            return answers

        if not (data or flags & FIN):
            return more()
        if sequence != connection.expected:
            return [segment(connection, ACK)]
        connection.expected += len(data) + bool(flags & FIN)
        answers = [segment(connection, ACK)]
        if data and not connection.is_closed:
            connection.waiting, connection.is_closed = self.talk(connection, data)
            if connection.is_closed and not connection.waiting:
                answers.append(segment(connection, FIN | ACK))
            answers += more()
        return answers
