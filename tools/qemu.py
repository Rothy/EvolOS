"""Runs EvolOS in QEMU, for the tests and for trying it out."""

import json
import os
import queue
import shutil
import socket
import struct
import subprocess
import sys
import threading
import time
from pathlib import Path

FIRMWARE = [
    ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
    ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
    ("/usr/share/edk2/ovmf/OVMF_CODE.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd"),
    ("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd"),
]
# What the kernel only reports, but no test may accept.
FAULTS = ("PANIC", "does not start")
# A stick answers at once, even if the disk of this PC is busy.
DRIVE = "if=none,format=raw,cache=unsafe"
# Without hardware acceleration, QEMU plays an AMD processor from before Zen.
# EvolOS does not trust the random numbers of those, so this makes it a Zen.
EMULATED = "max,family=23"
# From before Zen.
OLD_AMD = ("-cpu", "max,family=21")
# From 10.2 on, QEMU sleeps through finished reads if it waits with io_uring, so
# the firmware cannot read the stick: https://gitlab.com/qemu-project/qemu/-/issues/4581
# This filter for system calls refuses io_uring_setup (425) with EPERM. QEMU then uses epoll.
NO_IO_URING = b"".join(
    struct.pack("=HBBI", *step)
    for step in ((0x20, 0, 0, 0), (0x15, 0, 1, 425), (0x06, 0, 0, 0x50001), (0x06, 0, 0, 0x7FFF0000))
)
KEYS = {
    " ": "spc",
    "\n": "ret",
    ".": "dot",
    ",": "comma",
    "-": "minus",
    ":": "shift-semicolon",
    "/": "slash",
    "'": "apostrophe",
    "?": "shift-slash",
    "!": "shift-1",
}


def key_name(letter: str) -> str:
    name = KEYS.get(letter, letter.lower())
    return f"shift-{name}" if letter.isupper() else name


def find_qemu() -> str:
    qemu = os.environ.get("QEMU") or shutil.which("qemu-system-x86_64")
    fallback = Path(r"C:\Program Files\qemu\qemu-system-x86_64.exe")
    if qemu:
        return qemu
    if fallback.exists():
        return str(fallback)
    sys.exit("qemu-system-x86_64 not found.")


def find_firmware() -> tuple[str, str | None]:
    # QEMU for Windows and macOS brings the firmware, but no file for its
    # variables. The firmware then uses its built-in volatile replacement.
    program = Path(find_qemu()).resolve()
    for share in (program.parent / "share", program.parents[1] / "share" / "qemu"):
        code = share / "edk2-x86_64-code.fd"
        if code.exists():
            return str(code), None
    for code, variables in FIRMWARE:
        if Path(code).exists() and Path(variables).exists():
            return code, variables
    sys.exit("UEFI firmware (OVMF/edk2) for QEMU not found.")


def vt_d() -> tuple[str, ...]:
    """A PC whose devices can be limited."""
    # KVM would handle interrupts past VT-d otherwise, and QEMU refuses that.
    split = ("-machine", "kernel-irqchip=split") if os.environ.get("EVOLOS_ACCEL") == "kvm" else ()
    return (*split, "-device", "intel-iommu,intremap=on")


def can_filter() -> bool:
    """Whether `setpriv` can refuse system calls. Systems before it have a QEMU without the bug."""
    setpriv = shutil.which("setpriv")
    if not setpriv:
        return False
    options = subprocess.run([setpriv, "--help"], capture_output=True, text=True).stdout
    return "--seccomp-filter" in options


def command(
    image: Path | None,
    workdir: Path,
    memory_mib: int,
    cores: int,
    accelerators: tuple[str, ...],
    keeps: bool = False,
) -> list[str]:
    """QEMU uses the first accelerator that works. Only a stick that keeps what
    is written changes the image. Without an image, no stick is plugged in."""
    code, variables = find_firmware()
    flash = ["-drive", f"if=pflash,format=raw,readonly=on,file={code}"]
    if variables:
        vars_copy = workdir / "vars.fd"
        shutil.copyfile(variables, vars_copy)
        flash += ["-drive", f"if=pflash,format=raw,file={vars_copy}"]
    stick = [
        "-drive", f"{DRIVE},id=stick,snapshot={'off' if keeps else 'on'},file={image}",
        "-device", "usb-storage,id=plug,drive=stick,bootindex=0",
    ]
    start = []
    if sys.platform == "linux" and can_filter():
        steps = workdir / "no-io-uring.bpf"
        steps.write_bytes(NO_IO_URING)
        start = ["setpriv", "--no-new-privs", "--seccomp-filter", str(steps)]
    return [
        *start,
        find_qemu(),
        "-machine", "q35",
        *(part for name in accelerators for part in ("-accel", name)),
        "-cpu", EMULATED if accelerators == ("tcg",) else "max",
        "-smp", str(cores),
        "-m", str(memory_mib),
        *flash,
        "-device", "qemu-xhci,id=usb",
        *(stick if image else []),
        # QEMU would add a card that leads into the network of this PC.
        "-nic", "none",
        "-no-reboot",
    ]


class Guest:
    """A running machine without a window. The serial port is its log.

    EVOLOS_ACCEL chooses hardware acceleration: whpx on Windows, kvm on Linux.
    """

    def __init__(
        self,
        image: Path,
        workdir: Path,
        memory_mib: int = 1024,
        cores: int = 4,
        devices: tuple[str, ...] = (),
        keeps: bool = False,
    ):
        accelerator = os.environ.get("EVOLOS_ACCEL", "tcg")
        # With acceleration, the guest would get the processor of this PC.
        if OLD_AMD[1] in devices:
            accelerator = "tcg"
        self.has_stick = True
        self.has_screen = ("-vga", "none") not in zip(devices, devices[1:])
        self.command = lambda: [
            *command(
                image if self.has_stick else None,
                workdir, memory_mib, cores, (accelerator,), keeps,
            ),
            *devices,
        ]
        self._start()

    def _start(self) -> None:
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        self.output = ""
        self.end_reason: str | None = None
        self.process = subprocess.Popen(
            [
                *self.command(),
                "-display", "none",
                "-serial", "stdio",
                # Without this the reason for the end can get lost.
                "-no-shutdown",
                "-qmp", f"tcp:127.0.0.1:{port},server=on,wait=off",
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()
        self.control = self._connect(port).makefile("rwb")
        self.answers: queue.Queue[dict] = queue.Queue()
        self.listener = threading.Thread(target=self._listen, daemon=True)
        self.listener.start()
        self._execute("qmp_capabilities")

    def _connect(self, port: int) -> socket.socket:
        for _ in range(100):
            try:
                return socket.create_connection(("127.0.0.1", port))
            except OSError:
                if self.process.poll() is not None:
                    raise AssertionError(f"QEMU does not start: {self.output}") from None
                time.sleep(0.1)
        raise AssertionError("QEMU does not answer")

    def _execute(self, command: str, **arguments: object) -> None:
        request = {"execute": command, "arguments": arguments}
        self.control.write(json.dumps(request).encode() + b"\n")
        self.control.flush()
        try:
            answer = self.answers.get(timeout=30)
        except queue.Empty:
            raise AssertionError(f"QEMU does not answer to {command}") from None
        if "error" in answer:
            raise AssertionError(f"QEMU refuses {command}: {answer['error']['desc']}")

    def _listen(self) -> None:
        try:
            for line in self.control:
                message = json.loads(line)
                if message.get("event") == "SHUTDOWN":
                    self.end_reason = message["data"]["reason"]
                elif "return" in message or "error" in message:
                    self.answers.put(message)
        except OSError:
            pass  # QEMU has ended.

    def _check_faults(self) -> None:
        for fault in FAULTS:
            if fault in self.output:
                time.sleep(0.5)
                raise AssertionError(f"The guest reports {fault!r}")

    def _read(self) -> None:
        while chunk := self.process.stdout.read1(4096):
            self.output += chunk.decode("latin-1").replace("\r", "")

    def expect(self, needle: str, timeout: float, start: int = 0) -> int:
        """Waits for text in the log and returns the position behind it."""
        deadline = time.monotonic() + timeout
        while True:
            running = self.is_running()
            if not running:
                time.sleep(0.3)
            self._check_faults()
            position = self.output.find(needle, start)
            if position >= 0:
                return position + len(needle)
            if not running:
                raise AssertionError(f"The PC stopped before {needle!r} appeared")
            if time.monotonic() > deadline:
                raise AssertionError(f"Timeout: {needle!r} not seen")
            time.sleep(0.05)

    def cut_power(self, has_stick: bool) -> None:
        """Then the PC starts with the stick or without it."""
        self.stop()
        self.reader.join()
        self.listener.join()
        self.has_stick = has_stick
        self._start()

    def is_running(self) -> bool:
        return self.end_reason is None and self.process.poll() is None

    def do(self, line: str) -> None:
        """Runs a command of the QEMU monitor."""
        self._execute("human-monitor-command", **{"command-line": line})

    def expect_power_off(self, timeout: float) -> None:
        self.wait_for_end("guest-shutdown", timeout)

    def wait_for_end(self, reason: str, timeout: float) -> None:
        """A crash of the processor also stops the PC, but for another reason."""
        deadline = time.monotonic() + timeout
        while self.is_running() and time.monotonic() < deadline:
            time.sleep(0.05)
        time.sleep(0.3)
        self._check_faults()
        if self.end_reason != reason:
            raise AssertionError(f"The PC did not end with {reason}: {self.end_reason}")

    def pull_stick(self) -> None:
        self.do("device_del plug")

    def plug_stick(self, image: Path) -> None:
        self.do(f"drive_add 0 {DRIVE},id=again,file={image.as_posix()}")
        self.do("device_add usb-storage,id=plug,drive=again")

    def key(self, name: str) -> None:
        """Pressed and released at once. If QEMU released it later, a PC that is too
        busy could do so after half a second, and EvolOS would repeat the key."""
        keys = [{"type": "qcode", "data": part} for part in name.split("-")]
        self._execute("input-send-event", events=[
            {"type": "key", "data": {"down": is_down, "key": key}}
            for is_down, order in ((True, keys), (False, keys[::-1]))
            for key in order
        ])
        time.sleep(0.06)

    def point(self, x: float, y: float) -> None:
        """Moves a `usb-tablet` to a part of the width and of the height."""
        places = {"x": x, "y": y}
        self._execute("input-send-event", events=[
            {"type": "abs", "data": {"axis": axis, "value": round(place * 0x7FFF)}}
            for axis, place in places.items()
        ])
        time.sleep(0.03)

    def hold(self, is_down: bool) -> None:
        """The left button of the mouse."""
        button = {"type": "btn", "data": {"button": "left", "down": is_down}}
        self._execute("input-send-event", events=[button])
        time.sleep(0.03)

    def wheel_down(self, steps: int) -> None:
        for is_down in (True, False) * steps:
            button = {"type": "btn", "data": {"button": "wheel-down", "down": is_down}}
            self._execute("input-send-event", events=[button])
            time.sleep(0.03)

    def type(self, text: str) -> None:
        for letter in text:
            self.key(key_name(letter))

    def screenshot(self, target: Path) -> None:
        """Writes a picture. The ending chooses between png and ppm."""
        self._execute("screendump", filename=str(target), format=target.suffix[1:])

    def stop(self) -> None:
        if self.process.poll() is None:
            self.process.kill()
        self.process.wait()
