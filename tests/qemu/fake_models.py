"""A computer in the home network that runs a server for models."""

import json
import struct

from frames import ACK, FIN, RST, SYN, TCP, ipv4, packed, tcp

ADDRESS = "192.168.76.30"
PORT = 11434
NAME = "strong-model"
SEGMENT = 500


class Connection:
    def __init__(self, sequence: int):
        self.expected = sequence + 1
        self.sent = 1000
        self.request = b""
        self.has_answered = False


class ModelServer:
    mac = b"\x52\x55\x00\x00\x00\x30"

    def __init__(self, answer: list[str]):
        self.answer = answer
        self.is_on = True
        # Ends the connection in the middle of an answer.
        self.breaks_off = False
        self.conversations: list[list[tuple[str, str]]] = []
        self.connections: dict[int, Connection] = {}

    def receive(self, packet: bytes) -> list[bytes]:
        """Returns the packets that answer this one."""
        if not self.is_on or packet[9] != TCP:
            return []
        content = packet[20 : int.from_bytes(packet[2:4])]
        port, own_port, sequence = struct.unpack("!HHI", content[:8])
        flags, data = content[13], content[(content[12] >> 4) * 4 :]
        guest = packet[12:16]

        def segment(connection: Connection, flags: int, data: bytes = b"") -> bytes:
            numbers = (connection.sent, connection.expected)
            whole = tcp(packed(ADDRESS), guest, (own_port, port), numbers, flags, data)
            connection.sent += len(data) + bool(flags & (SYN | FIN))
            return ipv4(TCP, packed(ADDRESS), guest, whole)

        if flags & SYN:
            connection = Connection(sequence)
            if own_port != PORT:
                return [segment(connection, RST | ACK)]
            self.connections[port] = connection
            return [segment(connection, SYN | ACK)]
        connection = self.connections.get(port)
        if connection is None or not (data or flags & FIN):
            return []
        if sequence == connection.expected:
            connection.request += data
            connection.expected += len(data) + bool(flags & FIN)
        answers = [segment(connection, ACK)]
        if not connection.has_answered and (answer := self._answer(connection.request)):
            connection.has_answered = True
            parts = [answer[at : at + SEGMENT] for at in range(0, len(answer), SEGMENT)]
            answers += [segment(connection, ACK, part) for part in parts]
            answers.append(segment(connection, FIN | ACK))
        return answers

    def _answer(self, request: bytes) -> bytes | None:
        """Waits for the whole request."""
        head, end, body = request.partition(b"\r\n\r\n")
        if not end:
            return None
        if head.startswith(b"GET /v1/models "):
            models = json.dumps({"object": "list", "data": [{"id": NAME, "object": "model"}]})
            return f"HTTP/1.1 200 OK\r\nContent-Length: {len(models)}\r\n\r\n{models}".encode()
        if not head.startswith(b"POST /v1/chat/completions "):
            return b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
        fields = dict(line.split(b": ", 1) for line in head.split(b"\r\n")[1:])
        if len(body) < int(fields[b"Content-Length"]):
            return None
        question = json.loads(body)
        self.conversations.append([(said["role"], said["content"]) for said in question["messages"]])

        events = [{"delta": {"content": part}, "finish_reason": None} for part in self.answer]
        if self.breaks_off:
            events = events[:1]
        else:
            events.append({"delta": {}, "finish_reason": "stop"})
        lines = [f"data: {json.dumps({'choices': [event]})}\n\n" for event in events]
        rest = "" if self.breaks_off else "0\r\n\r\n"
        chunks = "".join(f"{len(line):x}\r\n{line}\r\n" for line in lines) + rest
        return f"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{chunks}".encode()
