"""Lets the builds of all copies of this repository on one PC take turns: python tools/turn.py cargo test ...

One build after the other finishes sooner than many at the same time, and the PC stays usable.
"""

import contextlib
import os
import subprocess
import sys
import time
from collections.abc import Iterator
from pathlib import Path

# Every copy has to find the same file. The system frees it when a program ends, also after a crash.
LOCK = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo") / "evolos-turn.lock"
# Whoever has the turn passes this on, so that a build inside of it does not wait for itself.
HELD = "EVOLOS_TURN"
# So many processors stay free for the person at the PC.
FREE = 4
LOOK_AGAIN = 0.5


def try_lock(file: int) -> bool:
    try:
        if sys.platform == "win32":
            import msvcrt

            os.lseek(file, 0, os.SEEK_SET)
            msvcrt.locking(file, msvcrt.LK_NBLCK, 1)
        else:
            import fcntl

            fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        return False
    return True


@contextlib.contextmanager
def turn(what: str) -> Iterator[None]:
    """Waits until no other build runs. GitHub has a computer for each run, so nobody waits there."""
    if HELD in os.environ or "CI" in os.environ:
        yield
        return
    LOCK.parent.mkdir(parents=True, exist_ok=True)
    note = LOCK.with_suffix(".txt")
    file = os.open(LOCK, os.O_RDWR | os.O_CREAT)
    try:
        begin = time.monotonic()
        if not try_lock(file):
            with contextlib.suppress(OSError):
                print(f"Waits for its turn. Now: {note.read_text(encoding='utf-8')}", file=sys.stderr, flush=True)
            while not try_lock(file):
                time.sleep(LOOK_AGAIN)
            print(f"Waited {time.monotonic() - begin:.0f} seconds.", file=sys.stderr, flush=True)
        with contextlib.suppress(OSError):
            note.write_text(f"{what} in {Path.cwd()}", encoding="utf-8")
        os.environ[HELD] = "1"
        try:
            yield
        finally:
            del os.environ[HELD]
    finally:
        # This also gives the turn to the next one.
        os.close(file)


def run(command: list[str], **more: object) -> subprocess.CompletedProcess:
    """Like `subprocess.run`, when it is the turn of this command. Cargo leaves some processors free."""
    with turn(" ".join(map(str, command[1:4]))):
        variables = dict(more.pop("env", None) or os.environ)
        variables[HELD] = "1"
        if "CI" not in os.environ:
            # A low priority would be worse: beside other work, such a build hardly moves, and all others wait for it.
            variables.setdefault("CARGO_BUILD_JOBS", str(max(1, (os.cpu_count() or 1) - FREE)))
        return subprocess.run(command, env=variables, **more)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    try:
        sys.exit(run(sys.argv[1:]).returncode)
    except KeyboardInterrupt:
        sys.exit(130)
