"""Writes a folder into a FAT32 disk image with one partition.

QEMU can present a folder as a disk by itself, but only up to about 500 MB.
That is too small for a language model.
"""

import os
import shutil
import struct
import sys
from collections.abc import Iterator
from pathlib import Path
from typing import BinaryIO

SECTOR = 512
CLUSTER_SECTORS = 8
CLUSTER = SECTOR * CLUSTER_SECTORS
RESERVED = 32
PARTITION_START = 2048
MIN_CLUSTERS = 66000
# 192 MB for what EvolOS saves and for its next versions, also behind a large model.
FREE_CLUSTERS = 49152
END_OF_CHAIN = 0x0FFFFFFF
# Where EvolOS keeps what it saves.
SYSTEM, SAVED = "EVOLOS", "SAVED"


def names(name: str) -> tuple[bytes, bytes]:
    """The short name, and before its entry the one for a longer name."""
    stem, _, extension = name.partition(".")
    if len(stem) <= 8 and len(extension) <= 3:
        return short_name(name), b""
    if len(name) > 13:
        raise ValueError(f"{name!r} has more than 13 letters")
    short = short_name(f"{stem[:6]}~1.{extension[:3]}")
    checksum = 0
    for letter in short:
        checksum = ((checksum << 7 | checksum >> 1) + letter) & 0xFF
    letters = name.encode("utf-16-le")
    letters = (letters + b"\0\0" * (len(name) < 13)).ljust(26, b"\xff")
    place = bytes([0, checksum])
    long = b"\x41" + letters[:10] + b"\x0f" + place + letters[10:22] + b"\0\0" + letters[22:]
    return short, long


def short_name(name: str) -> bytes:
    stem, _, extension = name.upper().partition(".")
    if not 1 <= len(stem) <= 8 or len(extension) > 3 or "." in extension:
        raise ValueError(f"{name!r} is not an 8.3 file name")
    return stem.ljust(8).encode("ascii") + extension.ljust(3).encode("ascii")


def entry(name: bytes, attributes: int, cluster: int, size: int) -> bytes:
    date = (2026 - 1980) << 9 | 1 << 5 | 1
    return struct.pack(
        "<11sBBBHHHHHHHI",
        name, attributes, 0, 0, 0, date, date, cluster >> 16, 0, date, cluster & 0xFFFF, size,
    )


class Image:
    def __init__(self, saved: Path | None = None) -> None:
        self.saved = saved
        self.fat = [0x0FFFFFF8, END_OF_CHAIN]
        self.content: list[tuple[int, Path | bytes]] = []

    def allocate(self, size: int) -> int:
        count = max(1, -(-size // CLUSTER))
        first = len(self.fat)
        self.fat += range(first + 1, first + count)
        self.fat.append(END_OF_CHAIN)
        return first

    def add_folder(self, folder: Path, parent: int, own: int | None = None) -> int:
        children = sorted(child for child in folder.iterdir() if not child.name.startswith("."))
        if self.saved and folder.name == SYSTEM:
            children = [child for child in children if child.name != SAVED] + [self.saved]
        own = own or self.allocate((2 * len(children) + 2) * 32)
        listing = b""
        if parent >= 0:
            listing += entry(b".          ", 0x10, own, 0) + entry(b"..         ", 0x10, parent, 0)
        for child in children:
            short, long = names(child.name)
            listing += long
            if child.is_dir():
                # Folders directly below the root refer to it as cluster 0.
                cluster = self.add_folder(child, 0 if parent < 0 else own)
                listing += entry(short, 0x10, cluster, 0)
            else:
                size = child.stat().st_size
                if size >= 1 << 32:
                    raise ValueError(f"{child.name} is too large. FAT32 takes files below 4 GB.")
                cluster = self.allocate(size) if size else 0
                listing += entry(short, 0x20, cluster, size)
                self.content.append((cluster, child))
        self.content.append((own, listing))
        return own


def write_image(folder: Path, target: Path, saved: Path | None = None) -> None:
    """With `saved`, a folder with this name takes its place in the system."""
    if saved and saved.name != SAVED:
        raise ValueError(f"{saved} has another name than {SAVED}")
    image = Image(saved)
    root = image.allocate((2 * len(list(folder.iterdir())) + 2) * 32)
    image.add_folder(folder, -1, root)

    clusters = max(MIN_CLUSTERS, len(image.fat) + FREE_CLUSTERS)
    fat_sectors = -(-(clusters + 2) * 4 // SECTOR)
    data_start = RESERVED + 2 * fat_sectors
    total = data_start + clusters * CLUSTER_SECTORS

    boot = struct.pack(
        "<3s8sHBHBHHBHHHIIIHHIHH12sBBBI11s8s",
        b"\xeb\x58\x90", b"EVOLOS  ", SECTOR, CLUSTER_SECTORS, RESERVED, 2, 0, 0, 0xF8, 0, 63, 255,
        PARTITION_START, total, fat_sectors, 0, 0, root, 1, 6, b"", 0x80, 0, 0x29,
        0x45564F4C, b"EVOLOS     ", b"FAT32   ",
    ).ljust(510, b"\0") + b"\x55\xaa"
    info = (
        struct.pack("<I480sIII12s", 0x41615252, b"", 0x61417272, 0xFFFFFFFF, 0xFFFFFFFF, b"")
        + struct.pack("<I", 0xAA550000)
    )
    partition = struct.pack(
        "<B3sB3sII", 0x80, b"\xfe\xff\xff", 0x0C, b"\xfe\xff\xff", PARTITION_START, total
    )
    fat = struct.pack(f"<{len(image.fat)}I", *image.fat)

    with target.open("wb") as out:
        out.truncate((PARTITION_START + total) * SECTOR)
        out.seek(446)
        out.write(partition)
        out.seek(510)
        out.write(b"\x55\xaa")
        base = PARTITION_START * SECTOR
        for copy in (0, 6):
            out.seek(base + copy * SECTOR)
            out.write(boot + info)
        for copy in range(2):
            out.seek(base + (RESERVED + copy * fat_sectors) * SECTOR)
            out.write(fat)
        for cluster, content in image.content:
            if not cluster:
                continue
            out.seek(base + data_start * SECTOR + (cluster - 2) * CLUSTER)
            if isinstance(content, bytes):
                out.write(content)
            else:
                with content.open("rb") as source:
                    while chunk := source.read(1 << 22):
                        out.write(chunk)
        # A PC that starts while this is still being written can wait too long for it.
        out.flush()
        os.fsync(out.fileno())


class Volume:
    """Reads an image of `write_image`, also after EvolOS ran on it."""

    def __init__(self, file: BinaryIO):
        self.file = file
        base = PARTITION_START * SECTOR
        file.seek(base)
        boot = file.read(SECTOR)
        fat_sectors, self.root = struct.unpack_from("<I4xI", boot, 36)
        file.seek(base + RESERVED * SECTOR)
        self.fat = file.read(fat_sectors * SECTOR)
        self.data_start = base + (RESERVED + 2 * fat_sectors) * SECTOR

    def places(self, cluster: int) -> Iterator[int]:
        """Where the clusters of a file are in the image."""
        for _ in range(len(self.fat) // 4):
            if not 2 <= cluster < 0x0FFFFFF8:
                return
            yield self.data_start + (cluster - 2) * CLUSTER
            cluster = struct.unpack_from("<I", self.fat, cluster * 4)[0] & 0x0FFFFFFF

    def clusters(self, cluster: int) -> Iterator[bytes]:
        for place in self.places(cluster):
            self.file.seek(place)
            yield self.file.read(CLUSTER)

    def entries(self, cluster: int) -> Iterator[tuple[bytes, int, int, int]]:
        listing = b"".join(self.clusters(cluster))
        for place in range(0, len(listing), 32):
            name, attributes = listing[place : place + 11], listing[place + 11]
            if name[:1] == b"\0":
                return
            # Deleted, a part of a long name, or the folder itself.
            if name[:1] in b"\xe5." or attributes & 0x08:
                continue
            high, low, size = struct.unpack_from("<H4xHI", listing, place + 20)
            yield name, attributes, high << 16 | low, size

    def find(self, *path: str) -> tuple[int, int] | None:
        """The first cluster and the size."""
        found = self.root, 0
        for wanted in path:
            entries = self.entries(found[0])
            found = next((entry[2:] for entry in entries if entry[0] == short_name(wanted)), None)
            if found is None:
                return None
        return found


def read_saved(image: Path, target: Path) -> bool:
    """Copies the files in EVOLOS/SAVED out of an image of `write_image`. The
    folder `target` is replaced, unless the image has none."""
    with image.open("rb") as file:
        volume = Volume(file)
        folder = volume.find(SYSTEM, SAVED)
        if folder is None:
            return False
        files = [entry for entry in volume.entries(folder[0]) if not entry[1] & 0x10]
        new = target.with_name(target.name + ".new")
        shutil.rmtree(new, ignore_errors=True)
        new.mkdir(parents=True)
        for name, _, cluster, size in files:
            stem, extension = name[:8].decode("ascii").strip(), name[8:].decode("ascii").strip()
            with (new / f"{stem}.{extension}".rstrip(".")).open("wb") as out:
                for part in volume.clusters(cluster):
                    out.write(part)
                out.truncate(size)
    shutil.rmtree(target, ignore_errors=True)
    new.rename(target)
    return True


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Usage: python tools/fat32.py FOLDER IMAGE")
    write_image(Path(sys.argv[1]), Path(sys.argv[2]))
