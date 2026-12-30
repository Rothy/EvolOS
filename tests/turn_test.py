"""Several programs want to build at the same time. Only one at a time may, also after one was killed."""

import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

TURN = Path(__file__).resolve().parent.parent / "tools" / "turn.py"
# Notes when it begins and ends.
WORK = "import sys,time; f=open(sys.argv[1],'a'); f.write('begin\\n'); f.flush(); time.sleep(0.3); f.write('end\\n')"


def start(home: Path, *command: str) -> subprocess.Popen:
    clean = {name: value for name, value in os.environ.items() if name not in ("CI", "EVOLOS_TURN")}
    return subprocess.Popen(
        [sys.executable, str(TURN), *command], env=clean | {"CARGO_HOME": str(home)},
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )


def one_after_the_other(home: Path) -> None:
    notes = home / "notes"
    programs = [start(home, sys.executable, "-c", WORK, str(notes)) for _ in range(4)]
    outputs = [program.communicate(timeout=30)[0] for program in programs]
    assert all(program.returncode == 0 for program in programs), outputs
    assert notes.read_text().split() == ["begin", "end"] * 4, notes.read_text()
    assert any("Waits for its turn" in output for output in outputs), outputs


def inside_of_a_turn(home: Path) -> None:
    program = start(home, sys.executable, str(TURN), sys.executable, "-c", "print('inside')")
    assert "inside" in program.communicate(timeout=30)[0]


def says_how_it_ended(home: Path) -> None:
    program = start(home, sys.executable, "-c", "raise SystemExit(7)")
    program.communicate(timeout=30)
    assert program.returncode == 7


def after_a_kill(home: Path) -> None:
    ready = home / "ready"
    code = "import sys,time; open(sys.argv[1],'w').close(); time.sleep(3)"
    killed = start(home, sys.executable, "-c", code, str(ready))
    while not ready.exists():
        time.sleep(0.05)
    killed.kill()
    program = start(home, sys.executable, "-c", "print('next')")
    assert "next" in program.communicate(timeout=30)[0]
    killed.communicate(timeout=30)


if __name__ == "__main__":
    for test in (one_after_the_other, inside_of_a_turn, says_how_it_ended, after_a_kill):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            test(Path(folder))
        print(f"OK: {test.__name__.replace('_', ' ')}.", flush=True)
