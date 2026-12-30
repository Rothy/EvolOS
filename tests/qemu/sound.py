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
GAP = "the speakers had nothing to play"
TRIES = 6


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

    def wait_for_end(self, before: int, timeout: float) -> tuple[array.array, array.array]:
        """What was played after so many frames, once the speakers rest or the time is over."""
        deadline = time.monotonic() + timeout
        last = before
        while time.monotonic() < deadline:
            # QEMU writes nothing while no sound is on its way.
            time.sleep(1.5)
            left, right = self.heard()
            if len(left) == last > before:
                return trim(left[before:], right[before:])
            last = len(left)
        left, right = self.heard()
        return trim(left[before:], right[before:])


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


def problem_of(left: array.array, right: array.array) -> str | None:
    """What is wrong with a recording of the melody: left, then right, then both."""
    if len(left) < 2.0 * RATE:
        return f"only {len(left) / RATE:.2f} seconds"
    if (silence := longest_silence(left, right)) >= UNHEARD:
        return f"{silence} frames of silence"
    sides = [(loudest(left, *part), loudest(right, *part)) for part in ((0.05, 0.35), (0.45, 0.75), (0.85, 1.2))]
    if [(l > 1000, r > 1000) for l, r in sides] != [(True, False), (False, True), (True, True)] or sides[0][1] or sides[1][0]:
        return f"the sides are {sides}"
    return None


def play_melody(guest: Guest, person, card: SoundCard) -> None:
    from boot_test import BOOT_TIMEOUT, REPLY_TIMEOUT, Picture

    guest.expect("[hda] sound 8086:293e: codec", BOOT_TIMEOUT)
    person.finish_setup()
    person.ask("show sound")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.look()
    # Into the section, where quieter, louder and mute come before the melody.
    guest.key("ret")
    for _ in range(3):
        person.press("tab")
    # QEMU throws away 42 ms whenever this PC lets it wait, see "drop buffer" in
    # its hw/audio/hda-codec.c. A mistake of EvolOS would be there every time.
    problems = []
    for _ in range(TRIES):
        gaps = guest.output.count(GAP)
        before = len(card.heard()[0])
        guest.key("ret")
        problem = problem_of(*card.wait_for_end(before, REPLY_TIMEOUT))
        if problem is None and guest.output.count(GAP) == gaps:
            break
        problems.append(problem or "EvolOS counted a gap")
    else:
        raise AssertionError(problems)
    if problems:
        print("This PC was busy:", problems)
    person.close_setup()
    person.shut_down()
