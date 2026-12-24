"""Somebody who claims to be GitHub, with a certificate that nobody trusts."""

import ssl
from pathlib import Path

from fake_server import Connection, FakeServer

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

    def talk(self, connection: Encrypted, data: bytes) -> tuple[bytes, bool]:
        if connection.tls is None:
            connection.tls = self.context.wrap_bio(
                connection.incoming, connection.outgoing, server_side=True
            )
        connection.incoming.write(data)
        try:
            connection.tls.do_handshake()
            self.requests.append(connection.tls.read())
        except ssl.SSLWantReadError:
            pass
        except ssl.SSLError:
            return connection.outgoing.read(), True
        return connection.outgoing.read(), False
