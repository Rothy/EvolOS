"""Lets the storage write files into a picture of a stick, cuts the power at
random and checks the file system with a reader of its own.

The reader follows the Microsoft FAT32 File System Specification, version 1.03,
and shares no code with EvolOS.
"""

import hashlib
import random
import shutil
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

import fat32  # noqa: E402
from build import find_cargo, host_target  # noqa: E402

WORK = ROOT / "target" / "fat32-test"
SECTOR = 512
ROUNDS = 40
END_OF_CHAIN = 0x0FFFFFF8
FOLDER, VOLUME = 0x10, 0x08


class Volume:
    """What a PC would see on the stick."""

    def __init__(self, picture: Path) -> None:
        self.picture = picture
        with picture.open("rb") as file:
            first = file.read(SECTOR)
            assert first[510:] == b"\x55\xaa" and first[450] == 0x0C
            self.start = struct.unpack_from("<I", first, 454)[0] * SECTOR
            file.seek(self.start)
            head = file.read(SECTOR)
            bytes_per_sector, self.per_cluster, reserved, copies = struct.unpack_from("<HBHB", head, 11)
            assert bytes_per_sector == SECTOR and copies == 2
            sectors, table_sectors = struct.unpack_from("<II", head, 32)
            self.root = struct.unpack_from("<I", head, 44)[0]
            file.seek(self.start + SECTOR)
            info = file.read(SECTOR)
            assert struct.unpack_from("<I", info)[0] == 0x41615252
            self.free_count = struct.unpack_from("<I", info, 488)[0]
            self.table_starts = [self.start + (reserved + copy * table_sectors) * SECTOR for copy in range(2)]
            self.data = self.start + (reserved + 2 * table_sectors) * SECTOR
            self.clusters = (sectors - reserved - 2 * table_sectors) // self.per_cluster
            self.tables = []
            for start in self.table_starts:
                file.seek(start)
                entries = file.read((self.clusters + 2) * 4)
                self.tables.append([entry & 0x0FFFFFFF for entry in struct.unpack(f"<{self.clusters + 2}I", entries)])

    def place(self, cluster: int) -> int:
        return self.data + (cluster - 2) * self.per_cluster * SECTOR

    def files(self) -> tuple[dict[str, bytes], set[int]]:
        """All files, and the clusters that are used by them and the folders."""
        table = self.tables[0]
        used: set[int] = set()
        found: dict[str, bytes] = {}
        with self.picture.open("rb") as file:

            def read(first: int) -> bytes:
                parts, cluster = [], first
                while cluster < END_OF_CHAIN:
                    assert 2 <= cluster < self.clusters + 2, f"cluster {cluster} does not exist"
                    assert cluster not in used, f"cluster {cluster} belongs to two files"
                    used.add(cluster)
                    file.seek(self.place(cluster))
                    parts.append(file.read(self.per_cluster * SECTOR))
                    cluster = table[cluster]
                return b"".join(parts)

            def visit(first: int, path: str) -> None:
                listing, has_ended = read(first), False
                names = set()
                for place in range(0, len(listing), 32):
                    entry = listing[place : place + 32]
                    if entry[0] == 0:
                        has_ended = True
                    if entry[0] in (0, 0xE5) or entry[11] & VOLUME or entry[0] == ord("."):
                        continue
                    assert not has_ended, f"{path} goes on behind its end"
                    name = path + "/" + entry[:11].decode("ascii")
                    assert name not in names, f"{name} is there twice"
                    names.add(name)
                    high, low, size = *struct.unpack_from("<H", entry, 20), *struct.unpack_from("<HI", entry, 26)
                    cluster = high << 16 | low
                    if entry[11] & FOLDER:
                        visit(cluster, name)
                        continue
                    content = read(cluster) if cluster else b""
                    whole = self.per_cluster * SECTOR
                    assert len(content) == -(-size // whole) * whole, f"{name} has a wrong length"
                    found[name] = content[:size]

            visit(self.root, "")
        return found, used

    def scatter(self, name: bytes, clusters: list[int]) -> None:
        """Adds a file with one byte in these clusters to the root."""
        with self.picture.open("r+b") as file:
            for cluster, following in zip(clusters, [*clusters[1:], 0x0FFFFFFF]):
                for start in self.table_starts:
                    file.seek(start + cluster * 4)
                    file.write(struct.pack("<I", following))
                file.seek(self.place(cluster))
                file.write(struct.pack("<I", cluster))
            file.seek(self.place(self.root))
            listing = file.read(self.per_cluster * SECTOR)
            free = next(place for place in range(0, len(listing), 32) if listing[place] == 0)
            file.seek(self.place(self.root) + free)
            size = len(clusters) * self.per_cluster * SECTOR
            entry = struct.pack("<11sB8xH4xHI", name, 0x20, clusters[0] >> 16, clusters[0] & 0xFFFF, size)
            file.write(entry)


def is_model(name: str) -> bool:
    return name.startswith("/EVOLOS     /SAVED      /MODEL")


def is_of_evolos(name: str) -> bool:
    return name == "/EVOLOS     /SAVED      /SETTINGSDAT" or is_model(name)


def others(files: dict[str, bytes]) -> dict[str, str]:
    return {
        name: hashlib.sha256(content).hexdigest() for name, content in files.items() if not is_of_evolos(name)
    }


def model(name: str) -> bytes:
    """What `pictures.rs` writes into the file with this id."""
    seed, size = map(int, name[1:].split("-"))
    return bytes((index * 7 + index // 251 + seed) & 0xFF for index in range(size))


def run(program: Path, *arguments: object) -> list[str]:
    done = subprocess.run([program, *map(str, arguments)], check=True, capture_output=True, text=True)
    return done.stdout.splitlines()


def make_picture(program: Path) -> Path:
    folder = WORK / "stick"
    saved = folder / "EVOLOS" / "SAVED"
    saved.mkdir(parents=True, exist_ok=True)
    run(program, "settings", saved / "SETTINGS.DAT")
    (saved / "HARDWARE.TXT").write_text("a report\n")
    (folder / "PHOTO.JPG").write_bytes(random.randbytes(3_000_000))
    (folder / "EMPTY.TXT").write_bytes(b"")
    picture = WORK / "stick.img"
    # Small clusters make a small picture and a long table.
    fat32.CLUSTER_SECTORS, fat32.CLUSTER = 2, 2 * SECTOR
    fat32.write_image(folder, picture)

    # What is left has holes at first, and only 13 MB lie in one piece.
    volume = Volume(picture)
    free = [cluster for cluster in range(2, volume.clusters + 2) if volume.tables[0][cluster] == 0]
    holes = [cluster for index, cluster in enumerate(free[:8000]) if index % 5 in (0, 1, 3)]
    volume.scatter(b"HOLES   BIN", holes)
    volume.scatter(b"LARGE   BIN", free[21_000:])
    return picture


def check_after_cut(picture: Path, before: dict[str, str]) -> None:
    files, _ = Volume(picture).files()
    assert others(files) == before, "a file of somebody else changed"


def check_at_rest(picture: Path, before: dict[str, str], said: list[str]) -> int:
    volume = Volume(picture)
    files, used = volume.files()
    assert others(files) == before, "a file of somebody else changed"
    assert volume.tables[0] == volume.tables[1], "the copies of the table differ"
    taken = {cluster for cluster, entry in enumerate(volume.tables[0]) if entry and cluster >= 2}
    assert taken == used, f"{len(taken - used)} clusters are lost"
    free = volume.clusters - len(used)
    assert volume.free_count in (0xFFFFFFFF, free), "the count of free clusters is wrong"
    *models, room = said
    assert room == f"room {free * volume.per_cluster * SECTOR}", room
    found = sorted(content for name, content in files.items() if is_model(name))
    assert found == sorted(model(line.split()[0]) for line in models), "the models differ"
    return len(models)


def check_kept() -> None:
    """What `run.py --keep` takes out of one stick is on the next one."""
    folder, kept, picture = WORK / "system", WORK / "kept" / "SAVED", WORK / "kept.img"
    shutil.rmtree(folder, ignore_errors=True)
    shutil.rmtree(kept.parent, ignore_errors=True)
    (folder / "EVOLOS").mkdir(parents=True)
    (folder / "EVOLOS" / "MANAGER.ELF").write_bytes(b"new")
    fat32.write_image(folder, picture)
    assert not fat32.read_saved(picture, kept) and not kept.exists(), "nothing was saved"
    contents = {"SETTINGS.DAT": random.randbytes(100_000), "EMPTY.TXT": b"", "SHORT": b"1"}
    (folder / "EVOLOS" / "SAVED").mkdir()
    for name, content in contents.items():
        (folder / "EVOLOS" / "SAVED" / name).write_bytes(content)
    fat32.write_image(folder, picture)
    assert fat32.read_saved(picture, kept)
    shutil.rmtree(folder / "EVOLOS" / "SAVED")
    fat32.write_image(folder, picture, kept)
    found = {file.name: file.read_bytes() for file in kept.iterdir()}
    assert found == contents, "the kept files differ"
    files = Volume(picture).files()[0]
    assert files["/EVOLOS     /SAVED      /SETTINGSDAT"] == contents["SETTINGS.DAT"]
    assert files["/EVOLOS     /MANAGER ELF"] == b"new"

    # A system larger than the smallest image leaves room for the same files.
    usual, fat32.MIN_CLUSTERS = fat32.MIN_CLUSTERS, 0
    fat32.write_image(folder, picture)
    fat32.MIN_CLUSTERS = usual
    volume = Volume(picture)
    free = (volume.clusters - len(volume.files()[1])) * fat32.CLUSTER
    assert free > 32 << 20, f"only {free} bytes are free"
    picture.unlink()


def main() -> None:
    cargo = [find_cargo(), "build", "--locked", "--profile", "test", "--target", host_target(), "--package", "evolos-storage"]
    subprocess.run([*cargo, "--example", "pictures"], cwd=ROOT, check=True)
    ending = ".exe" if sys.platform == "win32" else ""
    program = ROOT / "target" / host_target() / "debug" / "examples" / f"pictures{ending}"
    seed = int(sys.argv[1]) if len(sys.argv) > 1 else random.randrange(1 << 20)
    print(f"Seed {seed}", flush=True)
    random.seed(seed)
    WORK.mkdir(parents=True, exist_ok=True)
    check_kept()

    picture = make_picture(program)
    before = others(Volume(picture).files()[0])
    most = 0
    for number in range(1, ROUNDS + 1):
        writes = random.choice([200, 3000, 30_000])
        run(program, "use", picture, number, random.randrange(writes))
        check_after_cut(picture, before)
        if number % 3 == 0:
            run(program, "use", picture, 0, random.randrange(60))
            check_after_cut(picture, before)
        most = max(most, check_at_rest(picture, before, run(program, "use", picture, 0, 1 << 30)))
    assert most >= 4, "too few models at a time"
    picture.unlink()
    print(f"OK: {ROUNDS} power cuts harmed no file.")


if __name__ == "__main__":
    main()
