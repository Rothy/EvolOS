"""Builds the file that starts EvolOS Embedded on a Raumfeld Connector 2 from a USB stick.

The device looks for `connect2.img` if a person holds Reset while plugging it in.
Where its bootloader expects what is in embedded/ti/SOURCES.md.
"""

import argparse
import struct
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import ROOT, compile_package  # noqa: E402

TARGET = "armv7a-none-eabi"
IMAGE = ROOT / "target" / "connector2" / "connect2.img"
LOAD = 0x8000_8000
DESCRIPTIONS = 0x80_0000
SIZE = 0x84_0000
# The bootloader puts the version of the board into the name.
BOARDS = ("0-0", "0-1", "2-0", "2-1")


def program_of(elf: bytes) -> bytes:
    """What the program looks like in the memory of the device."""
    if elf[:6] != b"\x7fELF\x01\x01":
        sys.exit("This is no program for a 32 bit processor.")
    entry, headers = struct.unpack_from("<II", elf, 24)
    size, count = struct.unpack_from("<HH", elf, 42)
    memory = bytearray()
    for index in range(count):
        kind, offset, address, _, length = struct.unpack_from("<5I", elf, headers + index * size)
        if kind == 1 and length:
            start = address - LOAD
            if start < 0:
                sys.exit(f"A part of the program would be at {address:#x}, before {LOAD:#x}.")
            memory.extend(bytes(max(0, start + length - len(memory))))
            memory[start:start + length] = elf[offset:offset + length]
    if entry != LOAD:
        sys.exit(f"The program starts at {entry:#x} and not at {LOAD:#x}.")
    return bytes(memory)


def kernel_image(program: bytes) -> bytes:
    """Wraps the program in the header that the bootloader checks."""
    kinds = bytes((5, 2, 2, 0))  # Started like Linux, ARM, a kernel, not compressed.

    def header(checksum: int) -> bytes:
        return struct.pack(
            ">7I4s32s", 0x2705_1956, checksum, 0, len(program), LOAD, LOAD, zlib.crc32(program), kinds, b"EvolOS Embedded",
        )

    return header(zlib.crc32(header(0))) + program


def description() -> bytes:
    """The smallest device tree with the places that the bootloader fills in."""
    names = bytearray()
    body = bytearray()

    def text(value: str) -> bytes:
        data = value.encode() + b"\0"
        return data + bytes(-len(data) % 4)

    def value(name: str, data: bytes) -> None:
        body.extend(struct.pack(">3I", 3, len(data), len(names)) + data + bytes(-len(data) % 4))
        names.extend(name.encode() + b"\0")

    def begin(name: str) -> None:
        body.extend(struct.pack(">I", 1) + text(name))

    def end() -> None:
        body.extend(struct.pack(">I", 2))

    begin("")
    value("#address-cells", struct.pack(">I", 1))
    value("#size-cells", struct.pack(">I", 1))
    value("compatible", b"raumfeld,connector2\0ti,am33xx\0")
    value("model", b"Raumfeld Connector 2\0")
    begin("chosen")
    end()
    begin("memory")
    value("device_type", b"memory\0")
    value("reg", struct.pack(">II", 0x8000_0000, 256 << 20))
    end()
    begin("ocp")
    begin("ethernet@4A100000")
    begin("slave@0")
    value("mac-address", bytes(6))
    end()
    end()
    end()
    end()
    body.extend(struct.pack(">I", 9))
    reserved = 40
    start = reserved + 16
    total = start + len(body) + len(names)
    head = struct.pack(">10I", 0xD00D_FEED, total, start, start + len(body), reserved, 17, 16, 0, len(names), len(body))
    return head + bytes(16) + bytes(body) + bytes(names)


def file_system(files: dict[str, bytes]) -> bytes:
    """A small cramfs with one folder. Files are sorted by name."""
    def inode(mode: int, size: int, name_length: int, offset: int) -> bytes:
        return struct.pack("<III", mode, size, name_length // 4 | offset // 4 << 6)

    entries = {name: name.encode() + bytes(-len(name) % 4) for name in sorted(files)}
    first = 76
    place = first + sum(12 + len(name) for name in entries.values())
    folder, contents = bytearray(), bytearray()
    for name, padded in entries.items():
        data = files[name]
        blocks = [zlib.compress(data[at:at + 4096], 9) for at in range(0, len(data), 4096)]
        folder += inode(0o100644, len(data), len(padded), place) + padded
        end = place + 4 * len(blocks)
        ends = [end := end + len(block) for block in blocks]
        content = struct.pack(f"<{len(ends)}I", *ends) + b"".join(blocks)
        contents += content + bytes(-len(content) % 4)
        place += len(content) + -len(content) % 4
    size = place + -place % 4096

    def whole(checksum: int) -> bytes:
        head = struct.pack("<4I16s4I16s", 0x28CD_3D45, size, 3, 0, b"Compressed ROMFS", checksum, 0, 0, len(files) + 1, b"EvolOS")
        data = head + inode(0o040755, len(folder), 0, first) + folder + contents
        return data + bytes(size - len(data))

    return whole(zlib.crc32(whole(0)))


def image_of(program: bytes) -> bytes:
    kernel = kernel_image(program)
    names = [f"am33xx-raumfeld-connector-{board}.dtb" for board in BOARDS]
    store = file_system(dict.fromkeys(names, description()))
    if len(kernel) > DESCRIPTIONS or len(store) > SIZE - DESCRIPTIONS:
        sys.exit("The program is too large for the bootloader.")
    return (kernel.ljust(DESCRIPTIONS, b"\0") + store).ljust(SIZE, b"\0")


def build() -> Path:
    program = program_of((compile_package("evolos-ti", TARGET) / "evolos-ti").read_bytes())
    IMAGE.parent.mkdir(parents=True, exist_ok=True)
    IMAGE.write_bytes(image_of(program))
    return IMAGE


if __name__ == "__main__":
    argparse.ArgumentParser(description=__doc__.splitlines()[0]).parse_args()
    print(f"Ready: copy {build()} to a FAT32 USB stick, not into a folder. embedded/ti/README.md says how to go on.")
