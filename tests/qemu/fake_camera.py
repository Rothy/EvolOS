"""A USB camera of the standard class for a guest. QEMU carries its packets
over a socket, in the protocol that usbredir uses for real devices:
https://gitlab.freedesktop.org/spice/usbredir/-/blob/main/docs/usb-redirection-protocol.md
The numbers of the camera are from "USB Device Class Definition for Video
Devices", revision 1.5."""

import socket
import struct
import threading
import time
from collections.abc import Iterator
from pathlib import Path

PICTURES = Path(__file__).parent / "camera"

# Kinds of messages
HELLO, CONNECT, RESET, INTERFACES, ENDPOINTS = 0, 1, 3, 4, 5
SET_CONFIGURATION, GET_CONFIGURATION, CONFIGURATION = 6, 7, 8
SET_SETTING, GET_SETTING, SETTING = 9, 10, 11
START_STREAM, STOP_STREAM, STREAM = 12, 13, 14
CONTROL, BULK, ISOCHRONOUS = 100, 101, 102
# How something ended
GOOD, STALLED = 0, 4
# What this side can do: say the version of the device and the size of packets,
# number messages with 64 bits and send large bulk packets. QEMU wants the last
# three for the controller of the tests.
CAN = 1 << 1 | 1 << 4 | 1 << 5 | 1 << 6
HIGH_SPEED, NO_ENDPOINT = 2, 255

# For tests: https://pid.codes/1209/0001/
VENDOR, PRODUCT = 0x1209, 0x0001
NAMES = ["", "EvolOS tests", "Window camera"]
STREAMING, ENDPOINT = 1, 0x81
PROBE, COMMIT = 0x0100, 0x0200
ASK_INTERFACE, TELL_INTERFACE, ASK_DEVICE = 0xA1, 0x21, 0x80

# One packet with up to three parts of 1024 bytes in each millisecond.
PACKET = 3 * 1024
LARGE = 1024 | 2 << 11
EVERY_MILLISECOND = 4
# For bulk endpoints.
PAYLOAD = 16 << 10
SECOND = 10_000_000

JPEG_SIZE, JPEG_RATE = (1280, 720), 25
YUY2_SIZE, YUY2_RATE = (320, 240), 20
# White, yellow, cyan, green, magenta, red, blue and black, as brightness, blue and red.
BARS = [
    (235, 128, 128), (210, 16, 146), (170, 166, 16), (145, 54, 34),
    (106, 202, 222), (81, 90, 240), (41, 240, 110), (16, 128, 128),
]


def descriptor(*content: int | bytes) -> bytes:
    data = b"".join(bytes([part]) if isinstance(part, int) else part for part in content)
    return bytes([len(data) + 1]) + data


def word(value: int) -> bytes:
    return struct.pack("<H", value)


def interface(number: int, setting: int, endpoints: int, part: int) -> bytes:
    return descriptor(4, number, setting, endpoints, 0x0E, part, 0, 0)


def frame(kind: int, size: tuple[int, int], rate: int) -> bytes:
    bits = size[0] * size[1] * 16
    numbers = struct.pack("<HHIIIIBI", *size, bits, bits * rate, bits // 8, SECOND // rate, 1, SECOND // rate)
    return descriptor(0x24, kind, 1, 0, numbers)


def without_tables(jpeg: bytes) -> bytes:
    """Many cameras leave out the usual Huffman tables, and so does this one."""
    result, at = jpeg[:2], 2
    while jpeg[at + 1] != 0xDA:
        end = at + 2 + int.from_bytes(jpeg[at + 2 : at + 4])
        result += b"" if jpeg[at + 1] == 0xC4 else jpeg[at:end]
        at = end
    return result + jpeg[at:]


def bars(first: int) -> bytes:
    """The colors in a row, from this one on."""
    width, height = YUY2_SIZE
    colors = [BARS[(first + x * len(BARS) // width) % len(BARS)] for x in range(0, width, 2)]
    return b"".join(bytes([light, blue, light, red]) for light, blue, red in colors) * height


class FakeCamera:
    """Shows one of two pictures, so that a test decides when something changes."""

    # Several interfaces belong together.
    classes = (0xEF, 2, 1)
    product = PRODUCT

    def __init__(self, is_bulk: bool = False):
        self.is_bulk = is_bulk
        self.picture = 0
        # How often the guest wanted to see something, and whether it still does.
        self.starts = 0
        self.is_on = False
        if is_bulk:
            self.pictures = [bars(0), bars(3)]
            size, self.rate, self.payload = YUY2_SIZE, YUY2_RATE, PAYLOAD
            name = b"YUY2\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71"
            modes = descriptor(0x24, 4, 1, 1, name, 16, 1, 0, 0, 0, 0) + frame(5, size, self.rate)
        else:
            names = ("day.jpg", "night.jpg")
            self.pictures = [without_tables((PICTURES / name).read_bytes()) for name in names]
            size, self.rate, self.payload = JPEG_SIZE, JPEG_RATE, PACKET
            modes = descriptor(0x24, 6, 1, 1, 0, 1, 0, 0, 0, 0) + frame(7, size, self.rate)
        self.largest = size[0] * size[1] * 2
        self.configuration = self._configuration(modes)
        self.proposal = bytes(34)
        self.setting = 0
        self.connection: socket.socket | None = None
        self.sending = threading.Lock()
        self.stream: threading.Event | None = None
        self.payloads: Iterator[bytes] = iter(())
        self.listener = socket.create_server(("127.0.0.1", 0))
        threading.Thread(target=self._serve, daemon=True).start()

    def devices(self) -> tuple[str, ...]:
        port = self.listener.getsockname()[1]
        return (
            "-chardev", f"socket,id=camera,host=127.0.0.1,port={port}",
            "-device", "usb-redir,chardev=camera",
        )

    def stop(self) -> None:
        self._stop_stream()
        self.listener.close()
        if self.connection:
            self.connection.close()

    def _configuration(self, modes: bytes) -> bytes:
        clock = struct.pack("<I", 48_000_000)
        control = descriptor(0x24, 1, word(0x0110), word(13), clock, 1, STREAMING)
        about = descriptor(0x24, 1, 1, word(14 + len(modes)), ENDPOINT, 0, 2, 0, 0, 0, 1, 0)
        parts = [
            descriptor(11, 0, 2, 0x0E, 3, 0, 0),
            interface(0, 0, 0, 1),
            control,
            interface(STREAMING, 0, int(self.is_bulk), 2),
            about,
            modes,
        ]
        if self.is_bulk:
            parts.append(descriptor(5, ENDPOINT, 2, word(512), 0))
        else:
            for setting, size in enumerate((128, 1024, LARGE), 1):
                parts.append(interface(STREAMING, setting, 1, 2))
                parts.append(descriptor(5, ENDPOINT, 5, word(size), EVERY_MILLISECOND))
        content = b"".join(parts)
        return descriptor(2, word(9 + len(content)), 2, 1, 0, 0x80, 250) + content

    def _serve(self) -> None:
        """One guest after the other, because a test can start again."""
        while True:
            try:
                self.connection, _ = self.listener.accept()
                self.connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                self._talk(self.connection.makefile("rb"))
            except (OSError, EOFError, ValueError):
                pass
            self._stop_stream()
            if self.listener.fileno() < 0:
                return

    def _talk(self, source) -> None:
        # Only this first message has a short number, on both sides.
        hello = b"fake camera".ljust(64, b"\0") + struct.pack("<I", CAN)
        self.connection.sendall(struct.pack("<III", HELLO, len(hello), 0) + hello)
        _, length, _ = struct.unpack("<III", source.read(12))
        source.read(length)
        self._describe()
        device = struct.pack("<BBBBHHH", HIGH_SPEED, *self.classes, VENDOR, self.product, 0x0100)
        self._send(CONNECT, 0, device)
        while head := source.read(16):
            kind, length, number = struct.unpack("<IIQ", head)
            content = source.read(length)
            if len(content) < length:
                raise EOFError
            self._answer(kind, number, content)

    def _send(self, kind: int, number: int, content: bytes) -> None:
        with self.sending:
            self.connection.sendall(struct.pack("<IIQ", kind, len(content), number) + content)

    def _describe(self) -> None:
        """Which endpoints there are now. The ones towards the computer come second."""
        place = 16 + (ENDPOINT & 0x0F)
        kinds, times, interfaces, sizes = [NO_ENDPOINT] * 32, [0] * 32, [0] * 32, [0] * 32
        kinds[0] = kinds[16] = 0
        sizes[0] = sizes[16] = 64
        if self.is_bulk or self.setting:
            kinds[place], times[place] = (2, 0) if self.is_bulk else (1, 1 << EVERY_MILLISECOND - 1)
            interfaces[place] = STREAMING
            sizes[place] = 512 if self.is_bulk else (128, 1024, LARGE)[self.setting - 1]
        self._send(ENDPOINTS, 0, bytes(kinds + times + interfaces) + struct.pack("<32H", *sizes))
        lists = [[0, 1], [0x0E] * 2, [1, 2], [0, 0]]
        content = b"".join(bytes(part).ljust(32, b"\0") for part in lists)
        self._send(INTERFACES, 0, struct.pack("<I", 2) + content)

    def _answer(self, kind: int, number: int, content: bytes) -> None:
        if kind == RESET:
            self._stop_stream()
            self.setting = 0
        elif kind in (SET_CONFIGURATION, GET_CONFIGURATION):
            if kind == SET_CONFIGURATION:
                self._describe()
            self._send(CONFIGURATION, number, bytes([GOOD, 1]))
        elif kind in (SET_SETTING, GET_SETTING):
            if kind == SET_SETTING:
                self._stop_stream()
                if content[0] == STREAMING:
                    self.setting = content[1]
                self._describe()
            setting = self.setting if content[0] == STREAMING else 0
            self._send(SETTING, number, bytes([GOOD, content[0], setting]))
        elif kind == START_STREAM:
            self._stop_stream()
            self.stream = threading.Event()
            self._begin()
            threading.Thread(target=self._flow, args=(self.stream,), daemon=True).start()
            self._send(STREAM, number, bytes([GOOD, content[0]]))
        elif kind == STOP_STREAM:
            self._stop_stream()
            self._send(STREAM, number, bytes([GOOD, content[0]]))
        elif kind == CONTROL:
            self._control(number, content[:10], content[10:])
        elif kind == BULK:
            self._bulk(number, content)

    def _begin(self) -> None:
        self.starts += 1
        self.is_on = True
        self.payloads = self._make_payloads()

    def _control(self, number: int, head: bytes, data: bytes) -> None:
        _, request, about, _, value, index, length = struct.unpack("<BBBBHHH", head)
        answer = self._descriptor(value) if (about, request) == (ASK_DEVICE, 6) else None
        is_streaming = index & 0xFF == STREAMING
        if (about, request) == (TELL_INTERFACE, 1) and is_streaming and value in (PROBE, COMMIT):
            answer = b""
            self.proposal = data
            if value == COMMIT and self.is_bulk:
                self._begin()
        elif (about, request) == (ASK_INTERFACE, 0x81) and is_streaming and value == PROBE:
            sizes = struct.pack("<II", self.largest, self.payload)
            answer = self.proposal[:18] + sizes + self.proposal[26:]
        elif (about, request, value, index) == (0x02, 1, 0, ENDPOINT):
            # A camera without other settings knows only from this that it is over.
            answer = b""
            self.is_on = False
        status = GOOD if answer is not None else STALLED
        answer = (answer or b"")[:length]
        size = len(answer) if about & 0x80 else len(data)
        head = struct.pack("<BBBBHHH", head[0], request, about, status, value, index, size)
        self._send(CONTROL, number, head + answer)

    def _descriptor(self, what: int) -> bytes | None:
        kind, number = divmod(what, 256)
        if kind == 1:
            ids = struct.pack("<HHH", VENDOR, self.product, 0x0100)
            return descriptor(1, word(0x0200), *self.classes, 64, ids, 1, 2, 0, 1)
        if kind == 2:
            return self.configuration
        if kind == 3 and number < len(NAMES):
            return descriptor(3, NAMES[number].encode("utf-16-le") if number else word(0x0409))
        return None

    def _make_payloads(self) -> Iterator[bytes]:
        """Each has a head: whose turn it is, and whether the picture ends."""
        turn, room, start = 0, self.payload - 2, time.monotonic()
        while True:
            picture = self.pictures[self.picture]
            places = range(0, len(picture), room)
            for at in places:
                is_end = at == places[-1]
                yield bytes([2, 0x80 | turn | is_end << 1]) + picture[at : at + room]
            turn ^= 1
            start += 1 / self.rate
            while time.monotonic() < start:
                yield b""
            start = max(start, time.monotonic() - 1)

    def _flow(self, ended: threading.Event) -> None:
        """One packet for each millisecond. The clock of a PC sleeps longer than
        that, so some go together, and QEMU has room for 60 more."""
        begin, count = time.monotonic(), 0
        payloads = self.payloads
        head = struct.Struct("<BBH")
        try:
            while not ended.wait(0.002):
                due = int((time.monotonic() - begin) * 1000)
                # After a longer break, these would be too many.
                count = max(count, due - 60)
                for _ in range(due - count):
                    payload = next(payloads)
                    self._send(ISOCHRONOUS, 0, head.pack(ENDPOINT, GOOD, len(payload)) + payload)
                count = due
        except OSError:
            pass

    def _bulk(self, number: int, head: bytes) -> None:
        endpoint, _, low, stream, high = struct.unpack("<BBHIH", head[:10])
        length = high << 16 | low
        payload = next(self.payloads, None)
        status = STALLED if payload is None else GOOD
        while payload == b"":
            time.sleep(0.002)
            payload = next(self.payloads)
        payload = payload or b""
        length = min(len(payload), length)
        answer = struct.pack("<BBHIH", endpoint, status, length & 0xFFFF, stream, length >> 16)
        self._send(BULK, number, answer + payload[:length])

    def _stop_stream(self) -> None:
        self.is_on = False
        if self.stream:
            self.stream.set()
            self.stream = None
