"""NVMe disks with partitions, for the boot test."""

import struct
import tempfile
import uuid
import zlib
from pathlib import Path

BYTES = 64 << 20
ENTRIES = 128
EFI = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"
DATA = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7"
DISK_ID = bytes(range(16))
# Names and serial numbers belong to the owner.
SECRET = "Family"


def gpt(block: int, size: int, partitions: list[tuple[str, int, int]]) -> tuple[bytes, bytes]:
    """Takes the type, start and size of each partition in bytes. Returns the
    start and the end of a disk of this size."""
    table = b"".join(
        uuid.UUID(kind).bytes_le
        + DISK_ID
        + struct.pack("<QQQ", start // block, (start + length) // block - 1, 0)
        + SECRET.encode("utf-16-le").ljust(72, b"\0")
        for kind, start, length in partitions
    ).ljust(ENTRIES * 128, b"\0")
    last = size // block - 1
    backup_table = last - len(table) // block

    def header(here: int, other: int, table_at: int) -> bytes:
        def fields(checksum: int) -> bytes:
            return struct.pack(
                "<8sIIIIQQQQ16sQIII",
                b"EFI PART", 0x10000, 92, checksum, 0,
                here, other, 2 + len(table) // block, backup_table - 1,
                DISK_ID, table_at, ENTRIES, 128, zlib.crc32(table),
            )

        return fields(zlib.crc32(fields(0))).ljust(block, b"\0")

    protective = bytearray(block)
    protective[446:462] = struct.pack("<BBBBBBBBII", 0, 0, 2, 0, 0xEE, 255, 255, 255, 1, last)
    protective[510:512] = b"\x55\xaa"
    start = bytes(protective) + header(1, last, 2) + table
    # Without the backup the firmware writes one itself.
    end = table + header(last, 1, backup_table)
    return start, end


def gpt_image(block: int, partitions: list[tuple[str, int, int]]) -> bytes:
    start, end = gpt(block, BYTES, partitions)
    return start.ljust(BYTES - len(end), b"\0") + end


class FakeDisks:
    about = (
        "67 MB, GPT, EFI 10 MB, data 21 MB",
        "67 MB, GPT, data 31 MB",
    )

    def __init__(self, more: tuple[str, ...] = ()) -> None:
        self.more = more
        self.folder = tempfile.TemporaryDirectory()
        self.images = [
            (512, gpt_image(512, [(EFI, 1 << 20, 10 << 20), (DATA, 16 << 20, 20 << 20)])),
            (4096, gpt_image(4096, [(DATA, 1 << 20, 30 << 20)])),
        ]
        for index, (_, data) in enumerate(self.images):
            self._path(index).write_bytes(data)

    def _path(self, index: int) -> Path:
        return Path(self.folder.name) / f"disk{index}.img"

    def devices(self) -> list[str]:
        return [
            part
            for index, (block, _) in enumerate(self.images)
            for part in (
                "-drive",
                f"if=none,format=raw,id=ssd{index},file={self._path(index)}",
                "-device",
                f"nvme,drive=ssd{index},serial={SECRET}{index},"
                f"logical_block_size={block},physical_block_size={block}",
            )
        ] + list(self.more)

    def check_unchanged(self) -> None:
        for index, (_, data) in enumerate(self.images):
            assert self._path(index).read_bytes() == data, f"disk {index} is changed"

    def stop(self) -> None:
        self.folder.cleanup()
