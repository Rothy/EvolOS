"""A second stick with music, whose sound is recorded."""

import array
import math
import re
import time
import wave
from collections.abc import Sequence
from pathlib import Path

from fat32 import write_image
from qemu import Guest
from sound import RATE, TRIES, SoundCard

SAMPLES = Path(__file__).parents[2] / "services" / "player" / "samples"
SECONDS = 8
# The left side plays another tone each second, see make.py beside the samples.
TONES = [400 + 100 * second for second in range(SECONDS)]
WINDOW = RATE // 20
LOUD = 1000
# The driver looks every 5 ms and keeps 80 ms ahead, of which QEMU takes up to 42 at once.
LONG_PAUSE = 30


class MusicStick(SoundCard):
    def __init__(self):
        super().__init__()
        folder = Path(self.folder.name)
        music = folder / "music" / "Test music"
        music.mkdir(parents=True)
        for number, kind in enumerate(("mp3", "flac", "ogg"), 1):
            data = (SAMPLES / f"steps.{kind}").read_bytes()
            (music / f"{number} steps.{kind}").write_bytes(data)
        write_wave(music / "4 steps.wav")
        (music / "5 broken.mp3").write_bytes(b"This is no sound. " * 4000)
        self.image = folder / "music.img"
        write_image(folder / "music", self.image)

    def devices(self) -> tuple[str, ...]:
        return (
            *super().devices(),
            "-drive", f"if=none,format=raw,id=music,file={self.image.as_posix()}",
            "-device", "usb-storage,id=second,drive=music",
        )


def write_wave(path: Path) -> None:
    """The same tones at a rate that EvolOS has to change."""
    rate = 22_050
    frames = array.array("h")
    for tone in TONES:
        for place in range(rate):
            fade = min(1, place / rate * 100, (1 - place / rate) * 100)
            left = 0.5 * fade * math.sin(2 * math.pi * tone * place / rate)
            right = 0.1 * math.sin(2 * math.pi * 2000 * place / rate)
            frames.extend((round(left * 32767), round(right * 32767)))
    with wave.open(str(path), "wb") as file:
        file.setparams((2, 2, rate, 0, "NONE", ""))
        file.writeframes(frames.tobytes())


def tones(left: array.array) -> list[int]:
    """The tones in their order. QEMU may lose short pieces if this PC is busy."""
    heard: list[int] = []
    before = 0
    for start in range(0, len(left) - WINDOW, WINDOW):
        part = left[start : start + WINDOW]
        crossings = sum((one < 0) != (other < 0) for one, other in zip(part, part[1:]))
        tone = round(crossings * RATE / (2 * WINDOW) / 100) * 100
        # Between two tones, a part has a little of both.
        if tone == before and max(part) > LOUD and heard[-1:] != [tone]:
            heard.append(tone)
        before = tone
    return heard


def wait_for_tones(
    card: SoundCard, start: int, wanted: list[int], timeout: float, then: Sequence[int] = ()
) -> int:
    """Returns how much was recorded by then. If this PC is busy, some of the tones
    that come `then` can be there already."""
    known = [*wanted, *then]
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        left, _ = card.heard()
        heard = tones(left[start:])
        assert heard == known[: len(heard)], f"{heard} instead of {known}"
        if len(heard) >= len(wanted):
            return len(left)
        time.sleep(1)
    raise AssertionError(f"only {heard} of {wanted}")


def was_busy(log: str) -> bool:
    """Whether nobody let the driver run for a while. If it ran and had nothing
    to play, EvolOS itself was too slow."""
    pauses = [int(pause) for pause in re.findall(r"a gap after a pause of (\d+) ms", log)]
    assert "a program was late with its sound" not in log, "the player was too slow"
    assert all(pause >= LONG_PAUSE for pause in pauses), f"the sound came late, pauses of {pauses} ms"
    if pauses:
        print(f"The driver had to wait for {pauses} ms.")
    return bool(pauses)


def play_music(guest: Guest, person, card: MusicStick) -> None:
    from boot_test import BOOT_TIMEOUT, REPLY_TIMEOUT

    guest.expect("[hda] sound 8086:293e: codec", BOOT_TIMEOUT)
    person.finish_setup()
    person.look()
    install_player(guest, person)
    person.press("down")
    for _ in range(TRIES):
        log = len(guest.output)
        before = len(card.heard()[0])
        guest.key("ret")
        # One after the other, up to the damaged one.
        wait_for_tones(card, before, TONES * 4, 4 * SECONDS + REPLY_TIMEOUT)
        guest.expect("Failed(Unknown)", REPLY_TIMEOUT, log)
        if not was_busy(guest.output[log:]):
            break
    else:
        raise AssertionError("there was a gap each time")
    person.look()

    # The sentences work in the chat too.
    guest.key("esc")
    person.wait_for_chat()
    log = len(guest.output)
    guest.type("play 1 steps\n")
    guest.expect(": Plays", REPLY_TIMEOUT, log)
    guest.type("pause\n")
    guest.expect(": Pauses", REPLY_TIMEOUT, log)
    guest.type("jump to 0:06\n")
    person.look()
    before = len(card.heard()[0])
    log = len(guest.output)
    guest.type("go on\n")
    guest.expect(": Plays", REPLY_TIMEOUT, log)
    end_and_next = [*TONES[6:], *TONES[:2]]
    wait_for_tones(card, before, end_and_next, SECONDS + REPLY_TIMEOUT, TONES[2:])

    log = len(guest.output)
    guest.do("device_del second")
    guest.expect("Failed(Unreadable)", REPLY_TIMEOUT, log)
    was_busy(guest.output)
    person.look()
    remove_player(guest, person)
    person.shut_down()


def install_player(guest: Guest, person) -> None:
    """A new EvolOS has no player, and offers it to whoever wants music."""
    from boot_test import REPLY_TIMEOUT

    chat = person.look()
    assert "start player" not in guest.output, "nobody installed it"
    person.ask("show my music")
    person.wait("the question whether to install the player", lambda now: now != chat)
    question = person.look()
    assert "player is installed" not in guest.output, "nobody agreed"
    log = len(guest.output)
    person.press("shift-tab")
    guest.key("ret")
    guest.expect("player is installed", REPLY_TIMEOUT, log)
    guest.expect("start player", REPLY_TIMEOUT, log)
    guest.expect("[storage] saved ", REPLY_TIMEOUT, log)
    person.wait("the music", lambda now: now not in (chat, question))
    person.look()


def remove_player(guest: Guest, person) -> None:
    from boot_test import REPLY_TIMEOUT, Picture

    log = len(guest.output)
    person.ask("show parts")
    person.wait("EvolOS Setup", Picture.shows_setup)
    person.look()
    person.press("ret")  # Into the section
    person.press("ret")  # Remove
    person.look()
    assert "player is removed" not in guest.output, "nobody agreed"
    person.press("shift-tab")
    guest.key("ret")
    guest.expect("player is removed", REPLY_TIMEOUT, log)
    guest.expect("end player", REPLY_TIMEOUT, log)
    person.look()
    person.close_setup()
    chat = person.look()
    person.ask("show my music")
    person.wait("the question whether to install the player", lambda now: now != chat)
    person.look()
    assert "start player" not in guest.output[log:], "it came back by itself"
    guest.key("esc")
    person.wait("the chat", lambda now: now == chat)
