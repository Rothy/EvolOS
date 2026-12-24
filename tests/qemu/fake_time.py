"""Time servers in the internet: two agree, one is wrong and one is silent."""

import struct
import time

# The names are in services/network/src/times.rs, the addresses are reserved for documentation.
SERVERS = {
    "time.cloudflare.com": "203.0.113.11",
    "ptbtime1.ptb.de": "203.0.113.12",
    "ptbtime4.ptb.de": "203.0.113.13",
    "ntp.se": "203.0.113.14",
}
PORT = 123
WRONG, SILENT = SERVERS["ptbtime4.ptb.de"], SERVERS["ntp.se"]
# Seconds that the servers are ahead of this PC, whose time the guest starts with.
AHEAD = 100 * 24 * 3600
FROM_1900_TO_1970 = 2_208_988_800


def answer(server: str, question: bytes) -> bytes | None:
    if server == SILENT or len(question) != 48 or question[:40] != b"\x23" + bytes(39):
        return None
    now = time.time() + AHEAD + FROM_1900_TO_1970 + (3600 if server == WRONG else 0)
    stamp = struct.pack("!Q", int(now * (1 << 32)) % (1 << 64))
    head = b"\x24\x01\x06\xe8" + struct.pack("!II", 9, 9) + b"TEST"
    return head + bytes(8) + question[40:] + stamp + stamp
