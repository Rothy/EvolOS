"""A home network with a router, for a guest that must not reach a real one."""

import ipaddress
import os
import socket
import struct
import threading

import fake_time
from fake_device import ADDRESS as DEVICE
from fake_device import FakeDevice
from fake_github import FakeGitHub
from fake_models import ADDRESS as SERVER
from fake_models import ModelServer
from frames import ACK, RST, SYN, TCP, UDP, ipv4, packed, tcp, udp

ROUTER = "192.168.76.1"
ASSIGNED = "192.168.76.15"
NETMASK = "255.255.255.0"
ANSWER = "203.0.113.5"  # Reserved for documentation.

ARP, IPV4 = 0x0806, 0x0800
DNS_PORT, DHCP_SERVER, DHCP_CLIENT = 53, 67, 68
DISCOVER, OFFER, REQUEST, CONFIRM = 1, 2, 3, 5
MAC = b"\x52\x55\x00\x00\x00\x01"
BROADCAST = b"\xff" * 6


class FakeNetwork:
    def __init__(
        self,
        card: str = "virtio-net-pci",
        assigns: bool = True,
        server: ModelServer | None = None,
        device: FakeDevice | None = None,
        clock: str | None = None,
        has_random: bool = True,
        more: tuple[str, ...] = (),
        internet: type[FakeGitHub] = FakeGitHub,
    ):
        self.card = card
        self.assigns = assigns
        self.server = server
        self.device = device
        others = {SERVER: server, DEVICE: device}
        self.others = {packed(address): other for address, other in others.items() if other}
        # The date at which the clock of the PC starts.
        self.clock = clock
        # Whether the processor of the PC offers random numbers.
        self.has_random = has_random
        # Devices that have nothing to do with the network.
        self.more = more
        self.github = internet(ANSWER)
        self.has_internet = True
        # Who sent IPv4 packets, and where to.
        self.senders: set[str] = set()
        self.targets: set[tuple[str, int]] = set()
        self.guest = b""
        self.socket = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.socket.bind(("127.0.0.1", 0))
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
            probe.bind(("127.0.0.1", 0))
            self.port = probe.getsockname()[1]
        threading.Thread(target=self._serve, daemon=True).start()

    def devices(self) -> tuple[str, ...]:
        own = self.socket.getsockname()[1]
        address = "type=inet,{0}.host=127.0.0.1,{0}.port={1}"
        local = "local." + address.format("local", self.port)
        remote = "remote." + address.format("remote", own)
        return (
            "-netdev", f"dgram,id=net,{local},{remote}",
            "-device", f"{self.card},netdev=net",
            *(self.device.usb if self.device else ()),
            *(("-rtc", f"base={self.clock}") if self.clock else ()),
            *self.more,
            *(() if self.has_random else ("-cpu", "max,rdrand=off")),
        )

    def stop(self) -> None:
        self.socket.close()
        if self.device:
            self.device.stop()

    def _send(self, frame: bytes) -> None:
        self.socket.sendto(frame, ("127.0.0.1", self.port))

    def send_garbage(self) -> None:
        """Frames that are too short, cut off, or lie about their length."""
        header = self.guest + MAC
        for size in (1, 13, 14, 20, 60, 1514):
            self._send(os.urandom(size))
        for kind in (ARP, IPV4):
            for size in (0, 1, 19, 27, 200, 1500):
                self._send(header + struct.pack("!H", kind) + os.urandom(size))
        for protocol in (TCP, UDP):
            source, target = packed(ANSWER), packed(ASSIGNED)
            packet = ipv4(protocol, source, target, os.urandom(40))
            for size in (20, 21, 28, 60):
                self._send(header + struct.pack("!H", IPV4) + packet[:size])

    def _serve(self) -> None:
        while True:
            try:
                frame = self.socket.recv(65536)
            except ConnectionResetError:
                continue  # Windows reports this while QEMU does not listen yet.
            except OSError:
                return
            self.guest = frame[6:12]
            kind = int.from_bytes(frame[12:14])
            head = struct.pack("!H", kind)
            other = next((one for one in self.others.values() if one.mac == frame[:6]), None)
            if other and kind == IPV4:
                self._note(frame[14:])
                for answer in other.receive(frame[14:]):
                    self._send(self.guest + other.mac + head + answer)
                continue
            for answer in {ARP: self._arp, IPV4: self._ipv4}.get(kind, lambda _: [])(frame[14:]):
                self._send(self.guest + MAC + head + answer)

    def _arp(self, packet: bytes) -> list[bytes]:
        macs = {packed(ROUTER): MAC}
        macs |= {address: other.mac for address, other in self.others.items() if other.is_on}
        operation, wanted = int.from_bytes(packet[6:8]), packet[24:28]
        if operation != 1 or wanted not in macs:
            return []
        asker = packet[8:18]
        return [packet[:6] + b"\x00\x02" + macs[wanted] + wanted + asker]

    def _note(self, packet: bytes) -> tuple[int, int]:
        ports = struct.unpack("!HH", packet[20:24])
        self.senders.add(str(ipaddress.IPv4Address(packet[12:16])))
        self.targets.add((str(ipaddress.IPv4Address(packet[16:20])), ports[1]))
        return ports

    def _ipv4(self, packet: bytes) -> list[bytes]:
        source, target = packet[12:16], packet[16:20]
        content = packet[20 : int.from_bytes(packet[2:4])]
        ports = self._note(packet)
        if packet[9] == UDP and ports[1] == DHCP_SERVER and self.assigns:
            answer = udp(DHCP_SERVER, DHCP_CLIENT, self._dhcp(content[8:]))
            return [ipv4(UDP, packed(ROUTER), b"\xff" * 4, answer)]
        if packet[9] == UDP and target == packed(ROUTER) and ports[1] == DNS_PORT:
            answer = udp(DNS_PORT, ports[0], self._dns(content[8:]))
            return [ipv4(UDP, target, source, answer)]
        if packet[9] == UDP and ports[1] == fake_time.PORT and self.has_internet:
            time = fake_time.answer(str(ipaddress.IPv4Address(target)), content[8:])
            return [ipv4(UDP, target, source, udp(*ports[::-1], time))] if time else []
        if packet[9] == TCP and target == packed(ROUTER) and content[13] == SYN:
            numbers = (0, int.from_bytes(content[4:8]) + 1)
            refusal = tcp(target, source, ports[::-1], numbers, RST | ACK)
            return [ipv4(TCP, target, source, refusal)]
        if target == packed(ANSWER) and self.has_internet:
            return self.github.receive(packet)
        return []

    def _dhcp(self, question: bytes) -> bytes:
        options = question[240:]
        kind = options[options.index(b"\x35\x01") + 2]
        reply = {DISCOVER: OFFER, REQUEST: CONFIRM}[kind]
        head = b"\x02" + question[1:16] + packed(ASSIGNED) + packed(ROUTER) + question[24:240]
        values = [
            (53, bytes([reply])),
            (54, packed(ROUTER)),
            (51, struct.pack("!I", 3600)),
            (1, packed(NETMASK)),
            (3, packed(ROUTER)),
            (6, packed(ROUTER)),
        ]
        return head + b"".join(bytes([key, len(value)]) + value for key, value in values) + b"\xff"

    def _dns(self, question: bytes) -> bytes:
        end = question.index(b"\0", 12)
        name_and_kind = question[12 : end + 5]
        labels, at = [], 12
        while at < end:
            labels.append(question[at + 1 : at + 1 + question[at]].decode())
            at += 1 + question[at]
        address = fake_time.SERVERS.get(".".join(labels), ANSWER)
        head = question[:2] + struct.pack("!HHHHH", 0x8180, 1, 1, 0, 0)
        record = b"\xc0\x0c" + struct.pack("!HHIH", 1, 1, 60, 4) + packed(address)
        return head + name_and_kind + record
