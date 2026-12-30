"""Makes the sound files for the tests. They are in the repository, so nobody has to run this.

uv run --with numpy --with soundfile python services/player/samples/make.py

For eight seconds, the left side plays a tone that rises by 100 Hz each second, from 400 to 1100 Hz. The
right side plays 2000 Hz more quietly. So a test hears which second it is and which side.
"""

from pathlib import Path

import numpy
import soundfile

SECONDS = 8
FILES = {
    "steps.mp3": (44_100, "MP3", "MPEG_LAYER_III", 2),
    "steps.ogg": (44_100, "OGG", "VORBIS", 2),
    "steps.flac": (16_000, "FLAC", "PCM_16", 2),
}


def steps(rate: int, sides: int) -> numpy.ndarray:
    second = numpy.arange(rate) / rate
    fade = numpy.minimum(1, numpy.minimum(second, 1 - second) * 100)
    left = numpy.concatenate([0.5 * fade * numpy.sin(2 * numpy.pi * (400 + 100 * s) * second) for s in range(SECONDS)])
    right = 0.1 * numpy.sin(2 * numpy.pi * 2000 * numpy.arange(rate * SECONDS) / rate)
    return numpy.stack([left, right], axis=1) if sides == 2 else left


for name, (rate, kind, part, sides) in FILES.items():
    with soundfile.SoundFile(Path(__file__).with_name(name), "w", rate, sides, part, format=kind) as file:
        file.title = "Eight steps"
        file.artist = "EvolOS"
        file.write(steps(rate, sides))
