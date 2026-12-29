"""Checks the file for the Raumfeld Connector 2 and starts its program in QEMU.

QEMU has no such device. Its general ARM machine understands the same instructions
(ARMv7-A), but has a Cortex-A7 and not the Cortex-A8 of the device. Its memory lies
where the device has its registers, so the test reads there what the program has
written. Whether the lights really shine, only a real device can show.
"""

import json
import socket
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))

import connector2  # noqa: E402
from qemu import find_qemu  # noqa: E402

GPIO3 = 0x481A_E000
LIGHTS = {(1 << 4, 1 << 10), (1 << 10, 1 << 4)}
BOTH = 1 << 4 | 1 << 10
UART0 = 0x44E0_9000
UNDEFINED = 0xE7F0_00F0


def read_kernel(image: bytes) -> tuple[int, bytes]:
    """Reads the header in the way of `image_get_kernel` in U-Boot 2014.07."""
    magic, checksum, _, size, load, entry, data_checksum = struct.unpack_from(">7I", image)
    assert magic == 0x27051956, "wrong magic number"
    assert zlib.crc32(image[:4] + bytes(4) + image[8:64]) == checksum, "wrong checksum of the header"
    program = image[64:64 + size]
    assert zlib.crc32(program) == data_checksum, "wrong checksum of the program"
    assert image[28:32] == bytes((5, 2, 2, 0)), "wrong kind of image"
    assert load == entry == 0x8000_8000
    return load, program


def read_file(store: bytes, wanted: str) -> bytes:
    """Finds a file in the way of `cramfs_resolve` and `cramfs_uncompress` in U-Boot 2014.07."""
    magic, _, flags = struct.unpack_from("<3I", store)
    assert magic == 0x28CD3D45 and flags & ~0x7FF == 0
    mode, size, place = struct.unpack_from("<3I", store, 64)
    assert mode & 0o170000 == 0o040000
    folder = (place >> 6) * 4
    assert folder == 76, "the bootloader refuses another place for the folder"
    at = folder
    while at < folder + size:
        _, length, place = struct.unpack_from("<3I", store, at)
        name_length = (place & 63) * 4
        name = store[at + 12:at + 12 + name_length].rstrip(b"\0").decode()
        if name == wanted:
            start = (place >> 6) * 4
            count = (length + 4095) // 4096
            ends = struct.unpack_from(f"<{count}I", store, start)
            begins = (start + 4 * count, *ends)
            data = b"".join(zlib.decompress(store[a:b]) for a, b in zip(begins, ends))
            assert len(data) == length
            return data
        at += 12 + name_length
    raise AssertionError(f"{wanted} is missing")


def check_description(tree: bytes) -> None:
    magic, total, body, names, _, version, oldest = struct.unpack_from(">7I", tree)
    assert (magic, total, version, oldest) == (0xD00DFEED, len(tree), 17, 16)
    depth, at, found = 0, body, []
    while True:
        (kind,) = struct.unpack_from(">I", tree, at)
        at += 4
        if kind == 1:
            end = tree.index(b"\0", at)
            found.append(tree[at:end].decode())
            at, depth = (end + 4) // 4 * 4, depth + 1
        elif kind == 2:
            depth -= 1
        elif kind == 3:
            length, name = struct.unpack_from(">II", tree, at)
            assert tree.index(b"\0", names + name) < total
            at += 8 + (length + 3) // 4 * 4
        else:
            assert kind == 9 and depth == 0 and at == names
            break
    assert found[-3:] == ["ocp", "ethernet@4A100000", "slave@0"], found


class Board:
    """A machine without the hardware of the device. The serial port always says that it is ready."""

    def __init__(self, program: bytes, folder: Path):
        file = folder / "program.bin"
        file.write_bytes(program)
        qemu = Path(find_qemu())
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        self.process = subprocess.Popen([
            str(qemu.with_name(qemu.name.replace("x86_64", "arm"))),
            "-M", "virt", "-cpu", "cortex-a7", "-m", "2G", "-display", "none", "-serial", "none", "-monitor", "none",
            "-device", f"loader,file={file},addr={connector2.LOAD:#x},cpu-num=0,force-raw=on",
            "-device", f"loader,addr={UART0 + 0x14:#x},data=0x60,data-len=4",
            "-device", f"loader,addr={GPIO3 + 0x134:#x},data=0xffffffff,data-len=4",
            "-qmp", f"tcp:127.0.0.1:{port},server=on,wait=off",
        ])
        for _ in range(100):
            try:
                self.control = socket.create_connection(("127.0.0.1", port)).makefile("rwb")
                break
            except OSError:
                assert self.process.poll() is None, "QEMU does not start"
                time.sleep(0.1)
        self.control.readline()
        self.ask("qmp_capabilities")

    def ask(self, command: str, **arguments: object) -> object:
        self.control.write(json.dumps({"execute": command, "arguments": arguments}).encode() + b"\n")
        self.control.flush()
        while True:
            answer = json.loads(self.control.readline())
            assert "error" not in answer, answer
            if "return" in answer:
                return answer["return"]

    def word(self, address: int) -> int:
        answer = self.ask("human-monitor-command", **{"command-line": f"xp /1wx {address:#x}"})
        return int(str(answer).split(":")[1], 16)

    def signs(self, seconds: float) -> set[tuple[int, int]]:
        """Which lights were switched on and off."""
        found, end = set(), time.monotonic() + seconds
        while time.monotonic() < end:
            on, off = self.word(GPIO3 + 0x194), self.word(GPIO3 + 0x190)
            # Between both writes, the pair is only half new.
            if on | off == BOTH and on & off == 0:
                found.add((on, off))
            time.sleep(0.02)
        return found

    def stop(self) -> None:
        self.process.kill()
        self.process.wait()


def main() -> None:
    image = connector2.build().read_bytes()
    assert len(image) == 0x840000, "the bootloader reads exactly this much"
    _, program = read_kernel(image)
    for board in ("0-0", "0-1", "2-0", "2-1"):
        check_description(read_file(image[0x800000:], f"am33xx-raumfeld-connector-{board}.dtb"))
    print("OK: the bootloader finds the program and the description of each board.")

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        board = Board(program, Path(folder))
        try:
            assert board.signs(5) == LIGHTS, "the lights do not take turns"
            assert board.word(GPIO3 + 0x134) == 0xFFFFFFFF & ~BOTH, "other pins were changed"
            assert board.word(0x44E0_00B4) == 2, "the clock of the lights is off"
            assert (board.word(0x44E1_0918), board.word(0x44E1_0930)) == (0xF, 0xF)
            assert board.word(0x44E3_5048) == 0x5555, "the watchdog was not stopped"
            assert board.word(UART0) == ord("\n"), "nothing was said at the serial port"
        finally:
            board.stop()
        print("OK: the program runs, and the lights take turns.")

        # The instruction after `_start` that enters the program becomes one that no processor knows.
        call = next(at for at in range(0, 256, 4) if struct.unpack_from("<I", program, at)[0] >> 24 == 0xEB)
        broken = program[:call] + struct.pack("<I", UNDEFINED) + program[call + 4:]
        board = Board(broken, Path(folder))
        try:
            assert board.signs(3) == {(BOTH, 0), (0, BOTH)}, "a fault is not shown"
        finally:
            board.stop()
        print("OK: after a fault of the processor, both lights blink together.")


if __name__ == "__main__":
    main()
