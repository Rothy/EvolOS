"""A device with EvolOS Embedded in the home network. A program with the code
of a real one answers, so nothing about it is written a second time here."""

import subprocess
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

from build import find_cargo, host_target  # noqa: E402
from fake_server import Connection, FakeServer  # noqa: E402

ADDRESS = "192.168.76.40"
PORT = 48630
LIGHT_PIN = 8
LIGHT = "garden light"


class FakeDevice(FakeServer):
    mac = b"\x52\x55\x00\x00\x00\x40"

    def __init__(self) -> None:
        super().__init__(ADDRESS, PORT)
        self.is_on = True
        self.lock = threading.Lock()
        self.numbers: dict[int, int] = {}
        # How often somebody proved to be an owner.
        self.visits = 0
        cargo = [find_cargo(), "run", "--quiet", "--locked", "--target", host_target()]
        self.program = subprocess.Popen(
            [*cargo, "--package", "evolos-fake-device"],
            cwd=ROOT,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            encoding="ascii",
        )
        self.key = self._do("key")

    def _do(self, line: str) -> str:
        with self.lock:
            self.program.stdin.write(f"{line}\n")
            self.program.stdin.flush()
            answer = self.program.stdout.readline().strip()
        if self.program.poll() is not None:
            raise AssertionError("The fake device has ended")
        return answer

    def own(self, key: str, rights: str) -> None:
        assert self._do(f"own {key} {rights}") == "done"

    def light_is_on(self) -> bool:
        return self._do(f"pin {LIGHT_PIN}") == "high"

    def is_used(self, pin: int) -> bool:
        return self._do(f"pin {pin}") != "free"

    def receive(self, packet: bytes) -> list[bytes]:
        return super().receive(packet) if self.is_on else []

    def talk(self, connection: Connection, data: bytes) -> tuple[bytes, bool]:
        is_new = id(connection) not in self.numbers
        number = self.numbers.setdefault(id(connection), len(self.numbers))
        answer = self._do(f"data {number} {data.hex()}")
        if answer == "close":
            return b"", True
        self.visits += is_new and bool(answer)
        return bytes.fromhex(answer), False

    def stop(self) -> None:
        self.program.kill()
        self.program.wait()
