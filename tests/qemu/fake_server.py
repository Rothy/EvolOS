"""The part of TCP that a pretended server needs."""

import struct

from frames import ACK, FIN, RST, SYN, TCP, ipv4, packed, tcp

SEGMENT = 500


class Connection:
    def __init__(self, sequence: int):
        self.expected = sequence + 1
        self.sent = 1000
        self.is_closed = False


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
        if connection is None or not (data or flags & FIN):
            return []
        if sequence != connection.expected:
            return [segment(connection, ACK)]
        connection.expected += len(data) + bool(flags & FIN)
        answers = [segment(connection, ACK)]
        if data and not connection.is_closed:
            answer, connection.is_closed = self.talk(connection, data)
            parts = [answer[at : at + SEGMENT] for at in range(0, len(answer), SEGMENT)]
            answers += [segment(connection, ACK, part) for part in parts]
            if connection.is_closed:
                answers.append(segment(connection, FIN | ACK))
        return answers
