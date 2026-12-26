"""Turns the ready-made bootloader of the manufacturer into the file that we install.

Only needed for a new version. The result is in the repository.
"""

import argparse
import hashlib
import struct
import sys
import zipfile
from io import BytesIO
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RELEASE = "https://github.com/espressif/arduino-esp32/releases/download/4.0.0"
# SHA-256 from package_esp32_index.json of the release, file in the package, chip
# id in the header, oldest and newest revision of the chip from the sdkconfig.
CHIPS = {
    "esp32": ("2dd193923a6483a00116edfc7026a0789225e345785d4bd7a9871c5e14f8d927", "bootloader_dio_40m.elf", 0, 0, 399),
    "esp32c3": ("b0b156f7ee2b7f52f47ed08385a42b972c54288a1c8e5ea03be5515a9170d820", "bootloader_dio_80m.elf", 5, 3, 199),
}
WANTED = "CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y"
DESCRIPTION = ".dram0.bootdesc"
PROGBITS, LOADED = 1, 2


def segments(elf: bytes) -> tuple[int, list[tuple[int, bytes]]]:
    """The start address and what has to be in memory, the description first."""
    if elf[:6] != b"\x7fELF\x01\x01":
        sys.exit("The bootloader is not a 32-bit ELF file.")
    entry, _, table = struct.unpack_from("<III", elf, 24)
    size, count, names = struct.unpack_from("<HHH", elf, 46)
    sections = [struct.unpack_from("<10I", elf, table + index * size) for index in range(count)]

    def name(section: tuple) -> str:
        return elf[sections[names][4] + section[0]:].split(b"\0", 1)[0].decode()

    found = sorted((s for s in sections if s[1] == PROGBITS and s[2] & LOADED and s[5]), key=lambda s: s[3])
    result: list[tuple[int, bytes]] = []
    first = None
    for section in found:
        address, offset, length = section[3], section[4], section[5]
        data = elf[offset:offset + length]
        if name(section) == DESCRIPTION:
            first = address
        if result and result[-1][0] + len(result[-1][1]) == address:
            result[-1] = (result[-1][0], result[-1][1] + data)
        else:
            result.append((address, data))
    if first is None:
        sys.exit("The bootloader does not describe itself.")
    result.sort(key=lambda segment: segment[0] != first)
    if result[0][0] != first:
        sys.exit("The description is not at the start of its segment.")
    return entry, [(address, data + bytes(-len(data) % 4)) for address, data in result]


def image(elf: bytes, chip: int, oldest: int, newest: int) -> bytes:
    """The format is described under "Firmware Image Format" in the documentation of esptool."""
    entry, parts = segments(elf)
    # Dual mode, 4 MB at 80 MHz. espflash sets these for the board.
    out = bytearray(struct.pack("<BBBBI", 0xE9, len(parts), 2, 0x2F, entry))
    out += struct.pack("<B3sHBHH4sB", 0xEE, bytes(3), chip, oldest, oldest, newest, bytes(4), 1)
    checksum = 0xEF
    for address, data in parts:
        out += struct.pack("<II", address, len(data)) + data
        for byte in data:
            checksum ^= byte
    out += bytes(15 - len(out) % 16) + bytes([checksum])
    return bytes(out + hashlib.sha256(out).digest())


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("chip", choices=CHIPS)
    parser.add_argument("package", type=Path, help=f"the package for the chip from {RELEASE}")
    parser.add_argument("--check", action="store_true", help="only compare the result with the file in the repository")
    options = parser.parse_args()
    digest, name, number, oldest, newest = CHIPS[options.chip]

    package = options.package.read_bytes()
    if hashlib.sha256(package).hexdigest() != digest:
        sys.exit(f"This is not the original package for the {options.chip}.")
    with zipfile.ZipFile(BytesIO(package)) as files:
        if WANTED not in files.read(f"{options.chip}-libs/sdkconfig").decode().splitlines():
            sys.exit("This bootloader cannot go back to the old firmware.")
        result = image(files.read(f"{options.chip}-libs/bin/{name}"), number, oldest, newest)
    target = ROOT / "embedded" / "espressif" / "bootloader" / f"{options.chip}.bin"
    if options.check:
        same = target.read_bytes() == result
        sys.exit(None if same else "The file in the repository is a different one.")
    target.write_bytes(result)
    print(f"{target}: {len(result)} bytes")


if __name__ == "__main__":
    main()
