"""Packs what the pretended computers send."""

import ipaddress
import struct

TCP, UDP, ICMP_6 = 6, 17, 58
FIN, SYN, RST, ACK = 0x01, 0x02, 0x04, 0x10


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


def tcp(
    source: bytes,
    target: bytes,
    ports: tuple[int, int],
    numbers: tuple[int, int],
    flags: int,
    data: bytes = b"",
) -> bytes:
    segment = struct.pack("!HHIIBBHHH", *ports, *numbers, 5 << 4, flags, 0xFFFF, 0, 0) + data
    pseudo = source + target + struct.pack("!HH", TCP, len(segment))
    return segment[:16] + struct.pack("!H", checksum(pseudo + segment)) + segment[18:]


def ipv6(protocol: int, source: bytes, target: bytes, payload: bytes) -> bytes:
    """Also fills in the checksum of the payload."""
    at = {TCP: 16, ICMP_6: 2}[protocol]
    payload = payload[:at] + b"\0\0" + payload[at + 2 :]
    pseudo = source + target + struct.pack("!II", len(payload), protocol)
    payload = payload[:at] + struct.pack("!H", checksum(pseudo + payload)) + payload[at + 2 :]
    # Neighbors only believe a message that no router passed on.
    return struct.pack("!IHBB", 6 << 28, len(payload), protocol, 255) + source + target + payload
