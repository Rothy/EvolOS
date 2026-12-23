"""A home network with a router, for a guest that must not reach a real one."""

import ipaddress
import os
import socket
import struct
import threading

ROUTER = "192.168.76.1"
ASSIGNED = "192.168.76.15"
NETMASK = "255.255.255.0"
ANSWER = "203.0.113.5"  # Reserved for documentation.

ARP, IPV4 = 0x0806, 0x0800
TCP, UDP = 6, 17
SYN, SYN_ACK = 0x02, 0x12
DNS_PORT, DHCP_SERVER, DHCP_CLIENT = 53, 67, 68
DISCOVER, OFFER, REQUEST, ACK = 1, 2, 3, 5
MAC = b"\x52\x55\x00\x00\x00\x01"
BROADCAST = b"\xff" * 6


def packed(address: str) -> bytes:
    return ipaddress.IPv4Address(address).packed


def checksum(data: bytes) -> int:
    data += bytes(len(data) % 2)
    total = sum(struct.unpack(f"!{len(data) // 2}H", data))
    while total >> 16:
        total = (total & 0xFFFF) + (total >> 16)
    return ~total & 0xFFFF


def ipv4(protocol: int, source: bytes, target: bytes, payload: bytes) -> bytes:
    header = struct.pack(
        "!BBHHHBBH4s4s", 0x45, 0, 20 + len(payload), 0, 0, 64, protocol, 0, source, target
    )
    return header[:10] + struct.pack("!H", checksum(header)) + header[12:] + payload


def udp(source: int, target: int, payload: bytes) -> bytes:
    return struct.pack("!HHHH", source, target, 8 + len(payload), 0) + payload


def tcp(source: bytes, target: bytes, ports: tuple[int, int], sequence: int) -> bytes:
    segment = struct.pack("!HHIIBBHHH", *ports, 1000, sequence + 1, 5 << 4, SYN_ACK, 1024, 0, 0)
    pseudo = source + target + struct.pack("!HH", TCP, len(segment))
    return segment[:16] + struct.pack("!H", checksum(pseudo + segment)) + segment[18:]


class FakeNetwork:
    def __init__(self, card: str = "virtio-net-pci", assigns: bool = True):
        self.card = card
        self.assigns = assigns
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
        )

    def stop(self) -> None:
        self.socket.close()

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
            answer = {ARP: self._arp, IPV4: self._ipv4}.get(kind, lambda _: None)(frame[14:])
            if answer:
                self._send(self.guest + MAC + struct.pack("!H", kind) + answer)

    def _arp(self, packet: bytes) -> bytes | None:
        operation = int.from_bytes(packet[6:8])
        if operation != 1 or packet[24:28] != packed(ROUTER):
            return None
        asker = packet[8:18]
        return packet[:6] + b"\x00\x02" + MAC + packed(ROUTER) + asker

    def _ipv4(self, packet: bytes) -> bytes | None:
        source, target = packet[12:16], packet[16:20]
        content = packet[20 : int.from_bytes(packet[2:4])]
        ports = struct.unpack("!HH", content[:4])
        self.senders.add(str(ipaddress.IPv4Address(source)))
        self.targets.add((str(ipaddress.IPv4Address(target)), ports[1]))
        if packet[9] == UDP and ports[1] == DHCP_SERVER and self.assigns:
            answer = udp(DHCP_SERVER, DHCP_CLIENT, self._dhcp(content[8:]))
            return ipv4(UDP, packed(ROUTER), b"\xff" * 4, answer)
        if packet[9] == UDP and target == packed(ROUTER) and ports[1] == DNS_PORT:
            return ipv4(UDP, target, source, udp(DNS_PORT, ports[0], self._dns(content[8:])))
        if packet[9] == TCP and self.has_internet and content[13] == SYN:
            sequence = int.from_bytes(content[4:8])
            return ipv4(TCP, target, source, tcp(target, source, ports[::-1], sequence))
        return None

    def _dhcp(self, question: bytes) -> bytes:
        options = question[240:]
        kind = options[options.index(b"\x35\x01") + 2]
        reply = {DISCOVER: OFFER, REQUEST: ACK}[kind]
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
        name_and_kind = question[12 : question.index(b"\0", 12) + 5]
        head = question[:2] + struct.pack("!HHHHH", 0x8180, 1, 1, 0, 0)
        record = b"\xc0\x0c" + struct.pack("!HHIH", 1, 1, 60, 4) + packed(ANSWER)
        return head + name_and_kind + record
