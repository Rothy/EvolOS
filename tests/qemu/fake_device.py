"""A device with EvolOS Embedded in the home network. A program with the code
of a real one answers, so nothing about it is written a second time here."""

import socket
import subprocess
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

from build import find_cargo, host_target  # noqa: E402
from fake_server import Connection, FakeServer  # noqa: E402

ADDRESS = "192.168.76.40"
SECOND_ADDRESS = "192.168.76.41"
THIRD_ADDRESS = "192.168.76.42"
# Made from the number of its card, as a real device does it.
ADDRESS_6 = "fe80::5055:ff:fe00:40"
PORT = 48630
LIGHT_PIN = 8
LIGHT = "garden light"


class FakeDevice(FakeServer):
    """`login` is the name and the password of the only Wi-Fi around it, or else it joins
    any. `parts` are those that the program knows by one word, see its first lines."""

    def __init__(
        self,
        has_cable: bool = False,
        address: str = ADDRESS,
        login: tuple[str, str] | None = None,
        parts: str = "",
        beside_keyboard: bool = False,
    ) -> None:
        super().__init__(address, PORT)
        self.mac = b"\x52\x55\x00\x00\x00" + bytes.fromhex(address[-2:])
        self.is_on = True
        self.lock = threading.Lock()
        self.numbers: dict[Connection, int] = {}
        # How often somebody proved to be an owner.
        self.visits = 0
        self.cable: socket.socket | None = None
        cargo = [find_cargo(), "run", "--quiet", "--locked", "--target", host_target()]
        self.program = subprocess.Popen(
            [*cargo, "--package", "evolos-fake-device", "--", *parts.split()],
            cwd=ROOT,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            encoding="ascii",
        )
        self.key = self._do("key")
        self.wifi = f"network {' '.join(login)}" if login else "wifi"
        self.usb = self._plug(beside_keyboard) if has_cable else ()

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

    def login(self) -> str:
        """The name and the password of the Wi-Fi that it has, or `none`."""
        return self._do("login")

    def live_in(self, home: tuple[str, str], *others: tuple[str, str], version: str = "0.9.1") -> None:
        """It is in the first of these, and the others are around it as well. Each one is a
        name and a password."""
        self.have_firmware(version)
        for place, wifi in enumerate((home, *others)):
            word = "also" if place else "network"
            assert self._do(f"{word} {' '.join(wifi)} {self.address}") == "done"
        assert self._do(f"join {' '.join(home)}") == "done"
        assert self.login() == " ".join(home)

    def have_firmware(self, version: str) -> None:
        """It has had this one from the start."""
        assert self._do(f"runs {version}") == "done"

    def turn(self) -> int:
        """Another number after each change of its Wi-Fi, also after one that failed."""
        return int(self._do("turn"))

    def hold_radio(self, is_stuck: bool) -> None:
        """While it is stuck, the device never finds out whether it can join a Wi-Fi."""
        assert self._do(f"radio {'stuck' if is_stuck else 'works'}") == "done"

    def _plug(self, beside_keyboard: bool) -> tuple[str, ...]:
        """Puts the device on a cable too. Returns what QEMU needs for it."""
        assert self._do(f"{self.wifi} {ADDRESS} {ADDRESS_6}") == "done"
        self.cable = socket.create_server(("127.0.0.1", 0))
        port = self.cable.getsockname()[1]
        threading.Thread(target=self._serve_cable, daemon=True).start()
        chardev = ("-chardev", f"socket,id=cable,host=127.0.0.1,port={port}")
        serial = "usb-serial,chardev=cable,always-plugged=on"
        if not beside_keyboard:
            return *chardev, "-device", serial
        # The bus is the one of `qemu-xhci` in tools/qemu.py.
        return (
            *chardev,
            "-device", "usb-hub,bus=usb.0,port=3",
            "-device", "usb-kbd,bus=usb.0,port=3.1",
            "-device", f"{serial},bus=usb.0,port=3.2",
        )

    def _serve_cable(self) -> None:
        # QEMU starts again if the firmware could not read the stick.
        while True:
            try:
                guest, _ = self.cable.accept()
                with guest:
                    while data := guest.recv(4096):
                        guest.sendall(bytes.fromhex(self._do(f"cable {data.hex()}")))
            except (OSError, AssertionError, ValueError):
                if self.cable.fileno() < 0:
                    return

    def light_is_on(self) -> bool:
        return self._do(f"pin {LIGHT_PIN}") == "high"

    def trust(self, publisher: str) -> None:
        assert self._do(f"trust {publisher}") == "done"

    def pack(self, version: str) -> bytes:
        """A new firmware, signed by somebody whom the device does not know."""
        return bytes.fromhex(self._do(f"pack {version}"))

    def firmware(self) -> str:
        return self._do("firmware")

    def make_bare(self) -> bytes:
        """From now on, it is a new board at the cable. Returns the signed firmware for it."""
        return bytes.fromhex(self._do("bare"))

    def set_temperature(self, degrees: float) -> None:
        """A thermometer on the bus measures this from now on."""
        assert self._do(f"temperature {round(degrees * 1000)}") == "done"

    def move_window(self, is_open: bool) -> None:
        """There is a contact at it, if the device was made with one."""
        assert self._do(f"window {'open' if is_open else 'closed'}") == "done"

    def apply(self, pin: int, millivolts: int) -> None:
        assert self._do(f"apply {pin} {millivolts}") == "done"

    def is_used(self, pin: int) -> bool:
        return self._do(f"pin {pin}") != "free"

    def permits(self) -> str:
        """Which other devices may use what here."""
        return self._do("permits")

    def targets(self) -> str:
        """Which outputs of other devices it uses, and under which names."""
        return self._do("targets")

    def add_rule(self, output: str) -> None:
        assert self._do(f"rule {output}") == "done"

    def call(self, others: "tuple[FakeDevice, ...]") -> bool:
        """Lets it ask another device for what its rules want there. The bytes go
        directly from one to the other, without the packets of a network, but only
        to who has the address. Returns whether it wants something at all."""
        first = self._do("call")
        if first == "quiet":
            return False
        places, data = first.split()
        found = (one for one in others if one.is_on and one.address in places.split(","))
        other, line = next(found, None), Connection(0)
        while data != "done":
            answer = other.talk(line, bytes.fromhex(data))[0].hex() if other else ""
            data = self._do(f"hear {answer}".strip())
        return True

    def receive(self, packet: bytes) -> list[bytes]:
        return super().receive(packet) if self.is_on else []

    def talk(self, connection: Connection, data: bytes) -> tuple[bytes, bool]:
        is_new = connection not in self.numbers
        number = self.numbers.setdefault(connection, len(self.numbers))
        answer = self._do(f"data {number} {data.hex()}")
        if answer == "close":
            return b"", True
        self.visits += is_new and bool(answer)
        return bytes.fromhex(answer), False

    def stop(self) -> None:
        if self.cable:
            self.cable.close()
        self.program.kill()
        self.program.wait()
