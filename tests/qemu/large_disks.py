"""NVMe disks that are large enough for EvolOS, but take little room here.

They follow the QCOW2 Image Format of QEMU, version 2, docs/interop/qcow2.rst.
"""

import hashlib
import struct
import tempfile
import time
import uuid
from pathlib import Path

from fake_disks import DATA, EFI, SECRET, gpt

CLUSTER = 1 << 16
# Each table fills one cluster. The entry of a cluster in use has this bit.
PER_TABLE = CLUSTER // 8
USED = 1 << 63
PLACE = 0x00FFFFFFFFFFFE00
# Where the installer begins its partition, and what holds all files of the test.
START = 2048
SYSTEM_BYTES = 128 << 20
SECONDS_TO_WRITE = 60
FILES = b"photos of the family " * 5000


def padded(data: bytes) -> bytes:
    return data.ljust(-(-len(data) // CLUSTER) * CLUSTER, b"\0")


def write_disk(path: Path, size: int, parts: dict[int, bytes]) -> None:
    """Every part begins at a multiple of a cluster."""
    wanted: dict[int, bytes] = {}
    for start, data in parts.items():
        assert start % CLUSTER == 0
        data = padded(data)
        for at in range(0, len(data), CLUSTER):
            wanted[(start + at) // CLUSTER] = data[at : at + CLUSTER]
    tables = sorted({cluster // PER_TABLE for cluster in wanted})
    first_entries = -(-size // (CLUSTER * PER_TABLE))
    # Before them are the header, two clusters that count, and the first table.
    second = {table: 4 + index for index, table in enumerate(tables)}
    places = {cluster: 4 + len(tables) + index for index, cluster in enumerate(sorted(wanted))}
    count = 4 + len(tables) + len(places)
    header = struct.pack(
        ">4sIQIIQIIQQIIQ",
        b"QFI\xfb", 2, 0, 0, 16, size, 0, first_entries, 3 * CLUSTER, CLUSTER, 1, 0, 0,
    )
    first = [USED | second[at] * CLUSTER if at in second else 0 for at in range(first_entries)]
    with path.open("wb") as file:
        file.write(padded(header))
        file.write(padded(struct.pack(">Q", 2 * CLUSTER)))
        file.write(padded(struct.pack(f">{count}H", *[1] * count)))
        file.write(padded(struct.pack(f">{first_entries}Q", *first)))
        for table in tables:
            row = range(table * PER_TABLE, (table + 1) * PER_TABLE)
            entries = [USED | places[at] * CLUSTER if at in places else 0 for at in row]
            file.write(struct.pack(f">{PER_TABLE}Q", *entries))
        for cluster in sorted(wanted):
            file.write(wanted[cluster])


def read_disk(path: Path, start: int, size: int) -> bytes:
    """What the PC reads there. Both are multiples of a cluster."""
    found = []
    with path.open("rb") as file:
        first_entries, first_at = struct.unpack_from(">IQ", file.read(CLUSTER), 36)
        file.seek(first_at)
        first = struct.unpack(f">{first_entries}Q", file.read(first_entries * 8))
        tables: dict[int, tuple[int, ...]] = {}
        for cluster in range(start // CLUSTER, (start + size) // CLUSTER):
            table, index = divmod(cluster, PER_TABLE)
            if table not in tables:
                tables[table] = (0,) * PER_TABLE
                if place := first[table] & PLACE:
                    file.seek(place)
                    tables[table] = struct.unpack(f">{PER_TABLE}Q", file.read(CLUSTER))
            place = tables[table][index] & PLACE
            if place:
                file.seek(place)
                # The end of the file can be shorter.
                found.append(file.read(CLUSTER).ljust(CLUSTER, b"\0"))
            else:
                found.append(bytes(CLUSTER))
    return b"".join(found)


class LargeDisks:
    """Two disks with files. Writing is slow, so that the power can go meanwhile."""

    sizes = (40 << 30, 50 << 30)
    speed = 16 << 20

    def __init__(self) -> None:
        self.folder = tempfile.TemporaryDirectory()
        for index, size in enumerate(self.sizes):
            partitions = [(EFI, 1 << 20, 10 << 20), (DATA, 16 << 20, size - (32 << 20))]
            start, end = gpt(512, size, partitions)
            end = bytes(CLUSTER - len(end)) + end
            files = {(16 << 20) + CLUSTER: FILES, size // 2: FILES}
            write_disk(self.path(index), size, {0: start, size - CLUSTER: end, **files})
        self.before = [self._hash(index) for index in range(len(self.sizes))]

    def path(self, index: int) -> Path:
        return Path(self.folder.name) / f"large{index}.qcow2"

    def _hash(self, index: int) -> str:
        return hashlib.sha256(self.path(index).read_bytes()).hexdigest()

    def is_unchanged(self, index: int) -> bool:
        """The PC has to be off."""
        return self._hash(index) == self.before[index]

    def wait_for_writes(self, index: int) -> None:
        """Until a good part of EvolOS is there."""
        deadline = time.monotonic() + SECONDS_TO_WRITE
        while self.path(index).stat().st_size < 20 << 20:
            assert time.monotonic() < deadline, "nothing is written"
            time.sleep(0.05)

    def is_empty(self, index: int) -> bool:
        """Without partitions, neither at the start nor at the end."""
        size, path = self.sizes[index], self.path(index)
        ends = read_disk(path, 0, CLUSTER), read_disk(path, size - CLUSTER, CLUSTER)
        return not any(map(any, ends))

    def copy_system(self, index: int, target: Path) -> None:
        """Writes the start of the partition of EvolOS, with everything in use,
        as a stick with the old kind of table."""
        first = read_disk(self.path(index), 0, 1 << 20)
        kind, _, start, end = struct.unpack_from("<16s16sQQ", first, 1024)
        assert first[512:520] == b"EFI PART" and kind == uuid.UUID(EFI).bytes_le
        assert start == START
        table = bytearray(512)
        table[446:462] = struct.pack("<B3xB3xII", 0, 0x0C, start, end - start + 1)
        table[510:] = b"\x55\xaa"
        system = read_disk(self.path(index), start * 512, SYSTEM_BYTES)
        target.write_bytes(bytes(table).ljust(start * 512, b"\0") + system)

    def devices(self) -> list[str]:
        return [
            part
            for index in range(len(self.sizes))
            for part in (
                "-drive",
                f"if=none,format=qcow2,id=large{index},file={self.path(index)},"
                f"throttling.bps-write={self.speed}",
                "-device",
                f"nvme,drive=large{index},serial={SECRET}{index},bootindex={index + 1}",
            )
        ]

    def stop(self) -> None:
        self.folder.cleanup()
