"""Several programs want to build at the same time. Only a few may, the oldest first, also after one was killed."""

import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

TOOLS = Path(__file__).resolve().parent.parent / "tools"
sys.path.insert(0, str(TOOLS))

from turn import FIRST, PLACES  # noqa: E402

TURN = TOOLS / "turn.py"
# Notes when it begins and ends. Each note is a file: on Windows, two programs that write at the end of the
# same file at the same moment lose a line.
WORK = """import pathlib, sys, time
for word in ("begin", "end"):
    folder = pathlib.Path(sys.argv[1])
    folder.mkdir(exist_ok=True)
    (folder / f"{time.time_ns():020} {word} {sys.argv[2]}").touch(exist_ok=False)
    time.sleep(float(sys.argv[3]) if word == "begin" else 0)
"""


def clean(home: Path) -> dict[str, str]:
    kept = {name: value for name, value in os.environ.items() if name not in ("CI", "EVOLOS_TURN", FIRST)}
    return kept | {"CARGO_HOME": str(home)}


def start(home: Path, *command: str, more: dict[str, str] | None = None) -> subprocess.Popen:
    return subprocess.Popen(
        [sys.executable, str(TURN), *command], env=clean(home) | (more or {}),
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )


def work(home: Path, name: str, seconds: float, more: dict[str, str] | None = None) -> subprocess.Popen:
    return start(home, sys.executable, "-c", WORK, str(home / "notes"), name, str(seconds), more=more)


def wait_for(what: str, is_there) -> None:
    end = time.monotonic() + 30
    while not is_there():
        assert time.monotonic() < end, what
        time.sleep(0.02)


def notes(home: Path) -> list[str]:
    """In the order in which they were written."""
    folder = home / "notes"
    return [file.name.split(" ", 1)[1] for file in sorted(folder.iterdir())] if folder.exists() else []


def tickets(home: Path) -> int:
    folder = home / "evolos-turn"
    return len(list(folder.iterdir())) if folder.exists() else 0


def finish(*programs: subprocess.Popen) -> list[str]:
    outputs = [program.communicate(timeout=60)[0] for program in programs]
    assert all(program.returncode == 0 for program in programs), outputs
    return outputs


def only_a_few_at_once(home: Path) -> None:
    outputs = finish(*[work(home, str(number), 0.4) for number in range(6)])
    now = most = 0
    for note in notes(home):
        now += 1 if note.startswith("begin") else -1
        most = max(most, now)
    assert most == len(PLACES) and len(notes(home)) == 12, notes(home)
    assert any("Waits for its turn" in output for output in outputs), outputs


def the_oldest_is_next(home: Path) -> None:
    first = [work(home, f"first{number}", 6) for number in range(len(PLACES))]
    wait_for("all places are taken", lambda: len(notes(home)) == len(PLACES))
    waiting = []
    for number in range(4):
        waiting.append(work(home, str(number), 0.6))
        wait_for("it waits", lambda: tickets(home) == number + 1)
    finish(*first, *waiting)
    order = [note.split()[1] for note in notes(home) if note.startswith("begin") and "first" not in note]
    # Two begin at almost the same moment.
    assert {*order[:2]} == {"0", "1"} and {*order[2:]} == {"2", "3"}, order
    assert tickets(home) == 0


def the_test_agent_goes_first(home: Path) -> None:
    first = [work(home, f"first{number}", 6) for number in range(len(PLACES))]
    wait_for("all places are taken", lambda: len(notes(home)) == len(PLACES))
    waiting = []
    for number, more in enumerate(({}, {}, {FIRST: "1"}, {FIRST: "1"})):
        waiting.append(work(home, str(number), 0.6, more))
        wait_for("it waits", lambda: tickets(home) == number + 1)
    finish(*first, *waiting)
    order = [note.split()[1] for note in notes(home) if note.startswith("begin") and "first" not in note]
    assert {*order[:2]} == {"2", "3"} and {*order[2:]} == {"0", "1"}, order


def one_that_was_ended_holds_up_nobody(home: Path) -> None:
    first = [work(home, f"first{number}", 4) for number in range(len(PLACES))]
    wait_for("all places are taken", lambda: len(notes(home)) == len(PLACES))
    killed = work(home, "killed", 0)
    wait_for("it waits", lambda: tickets(home) == 1)
    killed.kill()
    killed.communicate(timeout=30)
    # The work of the first two goes on without them, but their turn is over.
    for program in first:
        program.kill()
    begin = time.monotonic()
    finish(work(home, "next", 0))
    assert "begin next" in notes(home) and "begin killed" not in notes(home), notes(home)
    assert time.monotonic() - begin < 20
    for program in first:
        program.communicate(timeout=30)


def inside_of_a_turn(home: Path) -> None:
    [output] = finish(start(home, sys.executable, str(TURN), sys.executable, "-c", "print('inside')"))
    assert "inside" in output


def says_how_it_ended(home: Path) -> None:
    program = start(home, sys.executable, "-c", "raise SystemExit(7)")
    program.communicate(timeout=30)
    assert program.returncode == 7


def one_at_a_time_in_a_copy(home: Path) -> None:
    code = f"""import sys; from pathlib import Path; sys.path.insert(0, {str(TOOLS)!r})
import turn
copy = Path({str(home)!r})
turn.run([sys.executable, "-c", {WORK!r}, str(copy / "notes"), sys.argv[1], "0.4"], copy=copy, check=True)"""
    programs = [subprocess.Popen(
        [sys.executable, "-c", code, str(number)], env=clean(home), stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, text=True,
    ) for number in range(3)]
    finish(*programs)
    assert [note.split()[0] for note in notes(home)] == ["begin", "end"] * 3, notes(home)


if __name__ == "__main__":
    for test in (
        only_a_few_at_once, the_oldest_is_next, the_test_agent_goes_first, one_that_was_ended_holds_up_nobody,
        inside_of_a_turn, says_how_it_ended, one_at_a_time_in_a_copy,
    ):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            test(Path(folder))
        print(f"OK: {test.__name__.replace('_', ' ')}.", flush=True)
