"""A home network with a router, for a guest that must not reach a real one."""

import ipaddress
import os
import queue
import socket
import struct
import threading
import time

import fake_time
from fake_device import ADDRESS_6 as DEVICE_6
from fake_device import FakeDevice
from fake_github import FakeGitHub
from fake_models import ModelServer
from frames import ACK, ICMP_6, RST, SYN, TCP, UDP, ipv4, ipv6, packed, tcp, udp

ROUTER = "192.168.76.1"
NETMASK = "255.255.255.0"
ANSWER = "203.0.113.5"  # Reserved for documentation.

ARP, IPV4, IPV6 = 0x0806, 0x0800, 0x86DD
ASKS_NEIGHBOR, IS_NEIGHBOR = 135, 136
DNS_PORT, DHCP_SERVER, DHCP_CLIENT = 53, 67, 68
DISCOVER, OFFER, REQUEST, CONFIRM = 1, 2, 3, 5
MAC = b"\x52\x55\x00\x00\x00\x01"
BROADCAST = b"\xff" * 6
# How often it looks for packets that got lost.
LOOK_AGAIN = 0.2


class SlowLine:
    """Carries so many bytes in a second, and each frame is on its way for a while.
    Nothing gets lost."""

    def __init__(self, rate: float, delay: float):
        self.rate, self.delay = rate, delay
        self.is_free = time.monotonic()
        self.frames: queue.Queue[tuple[float, FakeNetwork, bytes]] = queue.Queue()
        threading.Thread(target=self._carry, daemon=True).start()

    def take(self, to: "FakeNetwork", frame: bytes) -> None:
        self.is_free = max(self.is_free, time.monotonic()) + len(frame) / self.rate
        self.frames.put((self.is_free + self.delay, to, frame))

    def be_fast(self) -> float:
        """Whatever comes now arrives at once, but behind what is still on its way. Returns
        when the last of that arrives."""
        last = self.is_free + self.delay
        self.rate, self.delay = float("inf"), 0.0
        return last

    def _carry(self) -> None:
        while True:
            arrives, to, frame = self.frames.get()
            time.sleep(max(0.0, arrives - time.monotonic()))
            try:
                to._send(frame)
            except OSError:
                return  # The scene is over.


class FakeNetwork:
    def __init__(
        self,
        card: str = "virtio-net-pci",
        assigns: bool = True,
        server: ModelServer | None = None,
        device: FakeDevice | None = None,
        second_device: FakeDevice | None = None,
        third_device: FakeDevice | None = None,
        clock: str | None = None,
        has_random: bool = True,
        more: tuple[str, ...] = (),
        internet: type[FakeGitHub] = FakeGitHub,
        neighbor: "FakeNetwork | None" = None,
        third: "FakeNetwork | None" = None,
        number: int = 76,
        name: str = "net",
    ):
        self.card = card
        self.name = name
        self.router = f"192.168.{number}.1"
        self.mac = MAC[:4] + bytes([number - 76]) + MAC[5:]
        self.assigns = assigns
        self.server = server
        # Only this one has IPv6 and can have a cable.
        self.device = device
        self.all_devices = tuple(one for one in (device, second_device, third_device) if one)
        others = (*((server,) if server else ()), *self.all_devices)
        self.others = {packed(other.address): other for other in others}
        # The date at which the clock of the PC starts.
        self.clock = clock
        # Whether the processor of the PC offers random numbers.
        self.has_random = has_random
        # Devices that have nothing to do with the network.
        self.more = more
        # The guests there are in the same network and have other addresses.
        self.neighbors = [one for one in (neighbor, third) if one]
        self.assigned = f"192.168.{number}.15"
        self.guest_mac = "52:54:00:12:34:56"
        for place, one in enumerate(self.neighbors, 1):
            one.neighbors = [self, *(other for other in self.neighbors if other is not one)]
            one.assigned = f"192.168.76.{15 + place}"
            one.guest_mac = f"52:54:00:12:34:{56 + place}"
        # What the guest sent to its neighbors.
        self.passed: list[bytes] = []
        self.slow: SlowLine | None = None
        self.is_cut = False
        self.github = internet(ANSWER)
        self.has_internet = True
        # Who sent IPv4 packets, and where to.
        self.senders: set[str] = set()
        self.targets: set[tuple[str, int]] = set()
        self.guest = b""
        # The device answers only after it asked everybody where the guest is.
        self.guest_is_known = False
        self.held = b""
        self.socket = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.socket.bind(("127.0.0.1", 0))
        self.socket.settimeout(LOOK_AGAIN)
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
            "-netdev", f"dgram,id={self.name},{local},{remote}",
            "-device", f"{self.card},netdev={self.name},mac={self.guest_mac}",
            *(self.device.usb if self.device else ()),
            *(("-rtc", f"base={self.clock}") if self.clock else ()),
            *self.more,
            *(() if self.has_random else ("-cpu", "max,rdrand=off")),
        )

    def stop(self) -> None:
        self.socket.close()
        for server in (self.github, *self.others.values()):
            if server.sent_again:
                print(f"{server.address}: {server.sent_again} of {server.sent} packets sent again")
        for device in self.all_devices:
            device.stop()

    @property
    def neighbor(self) -> "FakeNetwork":
        return self.neighbors[0]

    def be_slow(self, rate: int, delay: float) -> None:
        """From each guest to its neighbors. The way into the internet stays fast."""
        for one in (self, *self.neighbors):
            one.slow = SlowLine(rate, delay)

    def be_fast(self) -> None:
        """Returns after everything that was still on its way has arrived."""
        lines = [one.slow for one in (self, *self.neighbors) if one.slow]
        last = max((line.be_fast() for line in lines), default=0.0)
        time.sleep(max(0.0, last - time.monotonic()))

    def cut(self) -> None:
        """No guest reaches a neighbor any more. The router and the internet stay, so nobody
        is told about it."""
        for one in (self, *self.neighbors):
            one.is_cut = True

    def mend(self) -> None:
        for one in (self, *self.neighbors):
            one.is_cut = False

    def _send(self, frame: bytes) -> None:
        self.socket.sendto(frame, ("127.0.0.1", self.port))

    def send_garbage(self) -> None:
        """Frames that are too short, cut off, or lie about their length."""
        header = self.guest + self.mac
        for size in (1, 13, 14, 20, 60, 1514):
            self._send(os.urandom(size))
        for kind in (ARP, IPV4):
            for size in (0, 1, 19, 27, 200, 1500):
                self._send(header + struct.pack("!H", kind) + os.urandom(size))
        for protocol in (TCP, UDP):
            source, target = packed(ANSWER), packed(self.assigned)
            packet = ipv4(protocol, source, target, os.urandom(40))
            for size in (20, 21, 28, 60):
                self._send(header + struct.pack("!H", IPV4) + packet[:size])

    def _send_again(self) -> None:
        servers = [(other.mac, other) for other in self.others.values() if other.is_on]
        if self.has_internet:
            servers.append((self.mac, self.github))
        for mac, server in servers:
            for packet in server.late():
                self._send(self.guest + mac + struct.pack("!H", IPV4) + packet)

    def _serve(self) -> None:
        looked = time.monotonic()
        while True:
            try:
                if time.monotonic() - looked > LOOK_AGAIN:
                    looked = time.monotonic()
                    self._send_again()
                frame = self.socket.recv(65536)
            except TimeoutError:
                continue
            except ConnectionResetError:
                continue  # Windows reports this while QEMU does not listen yet.
            except OSError:
                return
            self.guest = frame[6:12]
            if self.neighbors and frame[:6] != self.mac and not self.is_cut:
                self.passed.append(frame)
                slow = self.slow
                for neighbor in self.neighbors:
                    slow.take(neighbor, frame) if slow else neighbor._send(frame)
            kind = int.from_bytes(frame[12:14])
            if kind == IPV6:
                if self.device and self.device.is_on:
                    self._ipv6(frame[14:])
                continue
            head = struct.pack("!H", kind)
            other = next((one for one in self.others.values() if one.mac == frame[:6]), None)
            if other and kind == IPV4:
                self._note(frame[14:])
                for answer in other.receive(frame[14:]):
                    self._send(self.guest + other.mac + head + answer)
                continue
            for answer in {ARP: self._arp, IPV4: self._ipv4}.get(kind, lambda _: [])(frame[14:]):
                self._send(self.guest + self.mac + head + answer)

    def _arp(self, packet: bytes) -> list[bytes]:
        macs = {packed(self.router): self.mac}
        macs |= {address: other.mac for address, other in self.others.items() if other.is_on}
        operation, wanted = int.from_bytes(packet[6:8]), packet[24:28]
        if operation != 1 or wanted not in macs:
            return []
        asker = packet[8:18]
        return [packet[:6] + b"\x00\x02" + macs[wanted] + wanted + asker]

    def _ipv6(self, packet: bytes) -> None:
        """Only the device has it."""
        own, mac = ipaddress.IPv6Address(DEVICE_6).packed, self.device.mac
        size, protocol = struct.unpack("!HB", packet[4:7])
        guest, target, content = packet[8:24], packet[24:40], packet[40 : 40 + size]

        def send(to: bytes, mac_of_to: bytes, protocol: int, payload: bytes) -> None:
            head = mac_of_to + mac + struct.pack("!H", IPV6)
            self._send(head + ipv6(protocol, own, to, payload))

        if protocol == ICMP_6 and content[0] == ASKS_NEIGHBOR and content[8:24] == own:
            answer = struct.pack("!BBHI", IS_NEIGHBOR, 0, 0, 0x60000000) + own + b"\x02\x01" + mac
            send(guest, self.guest, ICMP_6, answer)
        elif protocol == ICMP_6 and content[0] == IS_NEIGHBOR and self.held:
            held, self.held, self.guest_is_known = self.held, b"", True
            self._ipv6(held)
        elif protocol == TCP and target == own and not self.guest_is_known:
            self.held = packet
            group = ipaddress.IPv6Address("ff02::1:ff00:0").packed[:13] + guest[13:]
            question = struct.pack("!BBHI", ASKS_NEIGHBOR, 0, 0, 0) + guest + b"\x01\x01" + mac
            send(group, b"\x33\x33" + group[12:], ICMP_6, question)
        elif protocol == TCP and target == own:
            self.targets.add((DEVICE_6, int.from_bytes(content[2:4])))
            # The server only knows IPv4. The rest of the message is the same.
            for answer in self.device.receive(ipv4(TCP, bytes(4), packed(self.device.address), content)):
                send(guest, self.guest, TCP, answer[20:])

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
            return [ipv4(UDP, packed(self.router), b"\xff" * 4, answer)]
        if packet[9] == UDP and target == packed(self.router) and ports[1] == DNS_PORT:
            answer = udp(DNS_PORT, ports[0], self._dns(content[8:]))
            return [ipv4(UDP, target, source, answer)]
        if packet[9] == UDP and ports[1] == fake_time.PORT and self.has_internet:
            now = fake_time.answer(str(ipaddress.IPv4Address(target)), content[8:])
            return [ipv4(UDP, target, source, udp(*ports[::-1], now))] if now else []
        if packet[9] == TCP and target == packed(self.router) and content[13] == SYN:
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
        head = b"\x02" + question[1:16] + packed(self.assigned) + packed(self.router) + question[24:240]
        values = [
            (53, bytes([reply])),
            (54, packed(self.router)),
            (51, struct.pack("!I", 3600)),
            (1, packed(NETMASK)),
            (3, packed(self.router)),
            (6, packed(self.router)),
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
