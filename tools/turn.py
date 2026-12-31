"""Lets the builds of all copies of this repository on one PC take turns: python tools/turn.py cargo test ...

A few builds after the others finish sooner than many at the same time, and the PC stays usable.
"""

import contextlib
import os
import subprocess
import sys
import time
from collections.abc import Iterator
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Every copy has to find the same files. The system frees them when a program ends, also after a crash.
HOME = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
# So many builds run at the same time.
PLACES = tuple(HOME / name for name in ("evolos-turn.lock", "evolos-turn-2.lock"))
# Whoever waits has a file here. The oldest one is next.
WAITING = HOME / "evolos-turn"
# Whoever has the turn passes this on, so that a build inside of it does not wait for itself.
HELD = "EVOLOS_TURN"
# Only for the test agent, whose rounds many others wait for. Its builds are next after those that run.
FIRST = "EVOLOS_TURN_FIRST"
# So many processors stay free for the person at the PC.
FREE = 4
LOOK_AGAIN = 0.5


def try_lock(path: Path) -> int | None:
    """The open file if nobody else has it. Closing it gives it back."""
    file = os.open(path, os.O_RDWR | os.O_CREAT)
    try:
        if sys.platform == "win32":
            import msvcrt

            msvcrt.locking(file, msvcrt.LK_NBLCK, 1)
        else:
            import fcntl

            fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        os.close(file)
        return None
    return file


def is_next(own: Path) -> bool:
    """Whether nobody waits for longer. Forgets those that were ended while they waited."""
    for other in sorted(WAITING.iterdir()):
        if other.name >= own.name:
            break
        with contextlib.suppress(OSError):
            file = try_lock(other)
            if file is None:
                return False
            os.close(file)
            other.unlink()
    return True


def note_of(place: Path) -> Path:
    return place.with_suffix(".txt")


def say_who_builds() -> None:
    now = []
    for place in PLACES:
        with contextlib.suppress(OSError):
            now.append(note_of(place).read_text(encoding="utf-8"))
    waiting = len(list(WAITING.iterdir())) - 1
    print(f"Waits for its turn behind {waiting} others. Now: {'; '.join(now)}", file=sys.stderr, flush=True)


def wait_for_place() -> tuple[int, Path]:
    """Returns the open file of the place, and the place."""
    WAITING.mkdir(parents=True, exist_ok=True)
    # Before all digits, also for older copies of this file.
    before = "-" if FIRST in os.environ else ""
    own = WAITING / f"{before}{time.time_ns():020}-{os.getpid()}"
    ticket = try_lock(own)
    begin, has_said = time.monotonic(), False
    try:
        while True:
            if is_next(own):
                for place in PLACES:
                    if (file := try_lock(place)) is not None:
                        if has_said:
                            print(f"Waited {time.monotonic() - begin:.0f} seconds.", file=sys.stderr, flush=True)
                        return file, place
            if not has_said:
                say_who_builds()
                has_said = True
            time.sleep(LOOK_AGAIN)
    finally:
        if ticket is not None:
            os.close(ticket)
        with contextlib.suppress(OSError):
            own.unlink()


@contextlib.contextmanager
def turn(what: str, copy: Path | None = ROOT) -> Iterator[None]:
    """Waits until it is next. GitHub has a computer for each run, so nobody waits there.

    Only one build at a time writes into the folder of a `copy`: a build for a test and one for people
    put different programs into the same place.
    """
    if HELD in os.environ or "CI" in os.environ:
        yield
        return
    files = []
    try:
        if copy:
            (copy / "target").mkdir(exist_ok=True)
            while (own := try_lock(copy / "target" / "turn.lock")) is None:
                time.sleep(LOOK_AGAIN)
            files.append(own)
        file, place = wait_for_place()
        files.append(file)
        with contextlib.suppress(OSError):
            note_of(place).write_text(f"{what} in {Path.cwd()}", encoding="utf-8")
        os.environ[HELD] = "1"
        try:
            yield
        finally:
            del os.environ[HELD]
    finally:
        # This also gives the turn to the next one.
        for file in reversed(files):
            os.close(file)


def run(command: list[str], copy: Path | None = ROOT, **more: object) -> subprocess.CompletedProcess:
    """Like `subprocess.run`, when it is the turn of this command. Cargo leaves some processors free."""
    with turn(" ".join(map(str, command[1:4])), copy):
        variables = dict(more.pop("env", None) or os.environ)
        variables[HELD] = "1"
        if "CI" not in os.environ:
            # A low priority would be worse: beside other work, such a build hardly moves, and all others wait for it.
            jobs = max(1, ((os.cpu_count() or 1) - FREE) // len(PLACES))
            variables.setdefault("CARGO_BUILD_JOBS", str(jobs))
        return subprocess.run(command, env=variables, **more)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    try:
        # It may be the turn.py of another copy than the one that is built, and Cargo has its own lock for each.
        sys.exit(run(sys.argv[1:], copy=None).returncode)
    except KeyboardInterrupt:
        sys.exit(130)
