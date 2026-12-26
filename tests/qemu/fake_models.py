"""A computer in the home network that runs a server for models."""

import json

from fake_server import Connection, FakeServer

ADDRESS = "192.168.76.30"
PORT = 11434
NAME = "strong-model"


class Conversation(Connection):
    def __init__(self, sequence: int):
        super().__init__(sequence)
        self.request = b""


class ModelServer(FakeServer):
    connection = Conversation
    mac = b"\x52\x55\x00\x00\x00\x30"

    def __init__(self, answer: list[str]):
        super().__init__(ADDRESS, PORT)
        self.answer = answer
        # These come first, one after another.
        self.first: list[list[str]] = []
        self.is_on = True
        # Ends the connection in the middle of an answer.
        self.breaks_off = False
        self.conversations: list[list[tuple[str, str]]] = []

    def receive(self, packet: bytes) -> list[bytes]:
        return super().receive(packet) if self.is_on else []

    def talk(self, connection: Conversation, data: bytes) -> tuple[bytes, bool]:
        connection.request += data
        answer = self._answer(connection.request)
        return answer or b"", answer is not None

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

        answer = self.first.pop(0) if self.first else self.answer
        events = [{"delta": {"content": part}, "finish_reason": None} for part in answer]
        if self.breaks_off:
            events = events[:1]
        else:
            events.append({"delta": {}, "finish_reason": "stop"})
        lines = [f"data: {json.dumps({'choices': [event]})}\n\n" for event in events]
        rest = "" if self.breaks_off else "0\r\n\r\n"
        chunks = "".join(f"{len(line):x}\r\n{line}\r\n" for line in lines) + rest
        return f"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{chunks}".encode()
