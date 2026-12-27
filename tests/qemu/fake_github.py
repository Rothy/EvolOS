"""Somebody who claims to be GitHub, with a certificate that only builds for tests trust."""

import re
import ssl
from pathlib import Path

from fake_server import Connection, FakeServer

ASSETS = "release-assets.githubusercontent.com"
CERTIFICATES = Path(__file__).resolve().parents[1] / "certificates"


class Encrypted(Connection):
    def __init__(self, sequence: int):
        super().__init__(sequence)
        self.incoming, self.outgoing = ssl.MemoryBIO(), ssl.MemoryBIO()
        self.tls: ssl.SSLObject | None = None


class FakeGitHub(FakeServer):
    connection = Encrypted

    def __init__(self, address: str):
        super().__init__(address, 443)
        self.context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.context.load_cert_chain(CERTIFICATES / "server.pem", CERTIFICATES / "server.key")
        self.context.sni_callback = lambda _, name, __: self.names.append(name)
        # Whom the guest asked for, and what it told this stranger.
        self.names: list[str] = []
        self.requests: list[bytes] = []
        # What it has, by path. Without files, it answers nothing.
        self.files: dict[str, bytes] = {}

    def talk(self, connection: Encrypted, data: bytes) -> tuple[bytes, bool]:
        if connection.tls is None:
            connection.tls = self.context.wrap_bio(
                connection.incoming, connection.outgoing, server_side=True
            )
        connection.incoming.write(data)
        try:
            connection.tls.do_handshake()
            request = connection.tls.read()
            self.requests.append(request)
            if self.files:
                connection.tls.write(self.answer(request.decode()))
                return connection.outgoing.read(), True
        except ssl.SSLWantReadError:
            pass
        except ssl.SSLError:
            return connection.outgoing.read(), True
        return connection.outgoing.read(), False

    def answer(self, request: str) -> bytes:
        """The real one also sends everybody to another server for the file."""
        path = request.split()[1]
        server = re.search(r"^Host: (\S+)\r$", request, re.MULTILINE)[1]
        content = self.files.get(path)
        if content is None:
            return b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
        if server != ASSETS:
            head = f"HTTP/1.1 302 Found\r\nLocation: https://{ASSETS}{path}\r\nContent-Length: 0\r\n\r\n"
            return head.encode()
        start = re.search(r"^Range: bytes=(\d+)-\r$", request, re.MULTILINE)
        if not start:
            return f"HTTP/1.1 200 OK\r\nContent-Length: {len(content)}\r\n\r\n".encode() + content
        first, last = int(start[1]), len(content) - 1
        fields = f"Content-Range: bytes {first}-{last}/{len(content)}\r\nContent-Length: {last + 1 - first}"
        return f"HTTP/1.1 206 Partial Content\r\n{fields}\r\n\r\n".encode() + content[first:]
