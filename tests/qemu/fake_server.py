"""The part of TCP that a pretended server needs."""

import struct

from frames import ACK, FIN, RST, SYN, TCP, ipv4, packed, tcp

SEGMENT = 500
# On its way at the same time. What gets lost does not come again.
WINDOW = 8000


class Connection:
    def __init__(self, sequence: int):
        self.expected = sequence + 1
        self.sent = 1000
        self.confirmed = 1000
        self.is_closed = False
        # What waits for room on the way.
        self.waiting = b""


class FakeServer:
    """Answers on one port. The connection may be of a class with more in it."""

    connection = Connection

    def __init__(self, address: str, port: int):
        self.address = address
        self.port = port
        self.connections: dict[int, Connection] = {}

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
            connection.sent += len(data) + bool(flags & (SYN | FIN))
            return ipv4(TCP, packed(self.address), guest, whole)

        if flags & SYN:
            connection = self.connection(sequence)
            if own_port != self.port:
                return [segment(connection, RST | ACK)]
            self.connections[port] = connection
            return [segment(connection, SYN | ACK)]
        connection = self.connections.get(port)
        if connection is None:
            return []
        if flags & ACK:
            connection.confirmed = int.from_bytes(content[8:12])

        def more() -> list[bytes]:
            answers = []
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
