"""A camera that does not follow the standard, and what a strong model brings along
for its driver. The requests and packets are made up."""

import struct
import time
from collections.abc import Iterator

from fake_camera import (
    ENDPOINT, EVERY_MILLISECOND, GOOD, JPEG_RATE, LARGE, STALLED, STREAMING,
    CONTROL, FakeCamera, descriptor, word,
)  # fmt: skip
from fake_network import FakeNetwork

CHIP = 0x51
GET_CHIP, SET_SIZE, SET_SENDING = 1, 2, 3
FROM_DEVICE, TO_DEVICE = 0xC0, 0x40
SIGN, IS_LAST = 0xA5, 0x40
# What only the manufacturer knows.
OWN = (0xFF, 0, 0)


class OddCamera(FakeCamera):
    """It sends only after a request, and it stays on until another one."""

    classes = OWN
    product = 0x0002

    def _configuration(self, modes: bytes) -> bytes:
        parts = [descriptor(4, 0, 0, 0, *OWN, 0), descriptor(4, STREAMING, 0, 0, *OWN, 0)]
        for setting, size in enumerate((128, 1024, LARGE), 1):
            parts.append(descriptor(4, STREAMING, setting, 1, *OWN, 0))
            parts.append(descriptor(5, ENDPOINT, 5, word(size), EVERY_MILLISECOND))
        content = b"".join(parts)
        return descriptor(2, word(9 + len(content)), 2, 1, 0, 0x80, 250) + content

    def _begin(self) -> None:
        self.payloads = self._make_payloads()

    def _stop_stream(self) -> None:
        is_on = self.is_on
        super()._stop_stream()
        self.is_on = is_on

    def _control(self, number: int, head: bytes, data: bytes) -> None:
        _, request, about, _, value, index, length = struct.unpack("<BBBBHHH", head)
        if about not in (FROM_DEVICE, TO_DEVICE):
            return super()._control(number, head, data)
        answer = None
        if (about, request) == (FROM_DEVICE, GET_CHIP):
            answer = bytes([CHIP])
        elif (about, request, value) == (TO_DEVICE, SET_SIZE, 0):
            answer = b""
        elif (about, request) == (TO_DEVICE, SET_SENDING) and (self.setting or value == 0):
            answer = b""
            self.starts += value
            self.is_on = value == 1
        status = GOOD if answer is not None else STALLED
        answer = (answer or b"")[:length]
        size = len(answer) if about & 0x80 else len(data)
        head = struct.pack("<BBBBHHH", head[0], request, about, status, value, index, size)
        self._send(CONTROL, number, head + answer)

    def _make_payloads(self) -> Iterator[bytes]:
        """Each has a head of four bytes: a sign, whether the picture ends, and a number."""
        room, start = self.payload - 4, time.monotonic()
        while True:
            while not self.is_on or time.monotonic() < start:
                yield b""
            picture = self.pictures[self.picture]
            places = range(0, len(picture), room)
            for at in places:
                flags = IS_LAST if at == places[-1] else 0
                yield bytes([SIGN, flags]) + word(at // room) + picture[at : at + room]
            start = max(start + 1 / JPEG_RATE, time.monotonic() - 1)


class CameraNetwork(FakeNetwork):
    """The network with the model, on a PC with this camera."""

    def __init__(self, server):
        self.camera = OddCamera()
        super().__init__(server=server, more=self.camera.devices())

    def stop(self) -> None:
        self.camera.stop()
        super().stop()


GUESS = """I think this is a webcam. EvolOS can show its picture. Is that right?

BUILD
"""

FILES = "sys/dev/usb/usbdi.h\n"

DESCRIPTION = """# Camera

It sends pictures in the format JPEG with 1280 x 720 points through interface 1, setting 3.

- `GET_CHIP` = 1 answers with 0x51 [the camera]
- `SET_SIZE` = 2 chooses the size, 0 is the only one [the camera]
- `SET_SENDING` = 3 switches the pictures on with 1 and off with 0 [the camera]

Bit 6 in the second byte of a packet marks the last one of a picture. No request changes
the camera for good.

BUILD
"""

CHECK = """Nothing found.

PASS
"""

PROGRAM = """// Shows the picture of a camera with a protocol of its own.
const FROM_DEVICE = 0xC0;
const TO_DEVICE = 0x40;
const GET_CHIP = 1;
const SET_SIZE = 2;
const SET_SENDING = 3;
const CHIP = 0x51;
const IS_LAST = 0x40;

function start() {
  const chip = usb.control(FROM_DEVICE, GET_CHIP, 0, 0, 1);
  if (!chip || chip[0] !== CHIP) return false;
  camera.modes([{ width: 1280, height: 720, format: "jpeg", rate: 25 }]);
}

function begin(mode) {
  if (!usb.control(TO_DEVICE, SET_SIZE, mode, 0, [])) return false;
  return { interface: 1, setting: 3, endpoint: 0x81, head: 4, last: { byte: 1, mask: IS_LAST } };
}

function go() {
  usb.control(TO_DEVICE, SET_SENDING, 1, 0, []);
}

function end() {
  usb.control(TO_DEVICE, SET_SENDING, 0, 0, []);
}
"""

REVIEW = """Nothing found.

PASS
"""

# The number of each packet becomes a part of the picture.
BROKEN = PROGRAM.replace("head: 4", "head: 2")
assert BROKEN != PROGRAM
