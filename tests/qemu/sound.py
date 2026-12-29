"""A PC with built-in sound, whose speakers write into a file."""

import array
import tempfile
import time
from pathlib import Path

from qemu import Guest

RATE = 48_000
# Of the file that QEMU writes. It fills in the length only at its end.
HEADER = 44
# Frames of silence in a row that nobody hears.
UNHEARD = 48


class SoundCard:
    def __init__(self, *more: str):
        self.folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.file = Path(self.folder.name) / "speakers.wav"
        self.more = more

    def devices(self) -> tuple[str, ...]:
        # A comma ends an option of QEMU, and folders of Windows have backslashes.
        path = self.file.as_posix()
        return (
            "-audiodev", f"wav,id=speakers,path={path},out.frequency={RATE}",
            "-device", "ich9-intel-hda",
            "-device", "hda-output,audiodev=speakers",
            *self.more,
        )

    def stop(self) -> None:
        self.folder.cleanup()

    def heard(self) -> tuple[array.array, array.array]:
        """The left and the right side of what was played so far."""
        data = self.file.read_bytes()[HEADER:]
        frames = array.array("h", data[: len(data) // 4 * 4])
        return frames[0::2], frames[1::2]

    def wait_for(self, seconds: float, timeout: float) -> tuple[array.array, array.array]:
        """Until so much was played that is not silence at its beginning."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            left, right = trim(*self.heard())
            if len(left) >= seconds * RATE:
                return left, right
            time.sleep(0.2)
        raise AssertionError(f"Only {len(left) / RATE:.2f} seconds were played")


def trim(left: array.array, right: array.array) -> tuple[array.array, array.array]:
    """Without the silence before and after it."""
    loud = [place for place, pair in enumerate(zip(left, right)) if any(pair)]
    if not loud:
        return left[:0], right[:0]
    part = slice(loud[0], loud[-1] + 1)
    return left[part], right[part]


def longest_silence(left: array.array, right: array.array) -> int:
    longest = run = 0
    for pair in zip(left, right):
        run = 0 if any(pair) else run + 1
        longest = max(longest, run)
    return longest


def loudest(side: array.array, start: float, end: float) -> int:
    part = side[round(start * RATE) : round(end * RATE)]
    return max(map(abs, part))


def play_melody(guest: Guest, person, card: SoundCard) -> None:
    from boot_test import BOOT_TIMEOUT, REPLY_TIMEOUT, Picture

    guest.expect("[hda] sound 8086:293e: codec", BOOT_TIMEOUT)
    person.finish_setup()
    person.ask("show sound")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.look()
    # Quieter, louder, mute, and then the melody.
    for _ in range(4):
        person.press("tab")
    guest.key("ret")
    # Left, then right, then both.
    left, right = card.wait_for(2.0, REPLY_TIMEOUT)
    assert longest_silence(left, right) < UNHEARD, longest_silence(left, right)
    assert loudest(left, 0.05, 0.35) > 1000 and loudest(right, 0.05, 0.35) == 0
    assert loudest(left, 0.45, 0.75) == 0 and loudest(right, 0.45, 0.75) > 1000
    assert loudest(left, 0.85, 1.2) > 1000 and loudest(right, 0.85, 1.2) > 1000
    person.close_setup()
    assert "nothing to play" not in guest.output
    person.shut_down()
