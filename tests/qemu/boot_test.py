"""Bootet EvolOS in QEMU von einem virtuellen USB-Stick und bedient den Prompt."""

import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

from build import DIST, build  # noqa: E402

BOOT_TIMEOUT = 120
REPLY_TIMEOUT = 20
ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
FIRMWARE = [
    # Die Windows-Version von QEMU liefert keine Variablendatei mit. Die Firmware
    # nutzt dann ihren eingebauten, flüchtigen Ersatz.
    (r"C:\Program Files\qemu\share\edk2-x86_64-code.fd", None),
    ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
    ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
]


def find_qemu() -> str:
    qemu = os.environ.get("QEMU") or shutil.which("qemu-system-x86_64")
    fallback = Path(r"C:\Program Files\qemu\qemu-system-x86_64.exe")
    if qemu:
        return qemu
    if fallback.exists():
        return str(fallback)
    sys.exit("qemu-system-x86_64 nicht gefunden.")


def find_firmware() -> tuple[str, str | None]:
    for code, variables in FIRMWARE:
        if Path(code).exists() and (variables is None or Path(variables).exists()):
            return code, variables
    sys.exit("UEFI-Firmware (OVMF/edk2) fuer QEMU nicht gefunden.")


class Guest:
    def __init__(self, workdir: Path):
        code, variables = find_firmware()
        flash = ["-drive", f"if=pflash,format=raw,readonly=on,file={code}"]
        if variables:
            vars_copy = workdir / "vars.fd"
            shutil.copyfile(variables, vars_copy)
            flash += ["-drive", f"if=pflash,format=raw,file={vars_copy}"]
        self.output = ""
        self.process = subprocess.Popen(
            [
                find_qemu(),
                "-machine", "q35",
                "-m", "512",
                *flash,
                "-drive", f"if=none,id=stick,format=raw,file=fat:rw:{DIST}",
                "-device", "qemu-xhci",
                "-device", "usb-storage,drive=stick,bootindex=0",
                "-display", "none",
                "-serial", "stdio",
                "-monitor", "none",
                "-no-reboot",
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self) -> None:
        while chunk := self.process.stdout.read(1):
            self.output += chunk.decode("latin-1")

    def text(self) -> str:
        return ANSI.sub("", self.output)

    def expect(self, needle: str, timeout: float, start: int = 0) -> None:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            text = self.text()[start:]
            if "PANIC" in text.upper():
                raise AssertionError("Panic im Gast")
            if needle in text:
                return
            if self.process.poll() is not None:
                raise AssertionError(f"QEMU beendet, bevor {needle!r} erschien")
            time.sleep(0.1)
        raise AssertionError(f"Timeout: {needle!r} nicht gesehen")

    def send(self, line: str) -> int:
        start = len(self.text())
        # QEMU unter Windows verwirft "\r" auf der seriellen Schnittstelle.
        for char in line + "\n":
            self.process.stdin.write(char.encode("ascii"))
            self.process.stdin.flush()
            time.sleep(0.03)
        return start


def run() -> None:
    build()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        guest = Guest(Path(tmp))
        try:
            guest.expect("EvolOS 0.1", BOOT_TIMEOUT)
            guest.expect("ai>", REPLY_TIMEOUT)

            start = guest.send("info")
            guest.expect("Arbeitsspeicher", REPLY_TIMEOUT, start)
            guest.expect("ai>", REPLY_TIMEOUT, start + len("ai>"))

            start = guest.send("hilfx\x08e")
            guest.expect("Befehle", REPLY_TIMEOUT, start)

            start = guest.send("Hallo EvolOS")
            guest.expect("Noch kein Sprachmodell", REPLY_TIMEOUT, start)

            guest.send("aus")
            guest.process.wait(timeout=REPLY_TIMEOUT)
        except (AssertionError, subprocess.TimeoutExpired) as error:
            print(guest.text()[-4000:])
            sys.exit(f"FEHLER: {error}")
        finally:
            if guest.process.poll() is None:
                guest.process.kill()
                guest.process.wait()
    print("OK: Boot, Prompt, Befehle, Korrekturtaste und Ausschalten funktionieren.")


if __name__ == "__main__":
    run()
