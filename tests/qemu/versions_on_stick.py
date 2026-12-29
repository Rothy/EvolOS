"""Puts another version of EvolOS onto a stick, as an update does."""

import hashlib
import struct
import subprocess
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

from fat32 import SYSTEM, Volume  # noqa: E402
from versions import KERNEL, LIST_FILE, TEST_KEY, TEST_ROOT, write_list  # noqa: E402

# In sdk/release.
FOLDER, CHOICE = "SYSTEM", "CHOICE.DAT"
PAGE, HEAD_BYTES = 4096, 20480
SAVED = b"EvolOS saved 1\n\0"


def make_key(name: str = "test-update-key") -> Path:
    """Only the builds of these tests trust the first one. All stay on this PC."""
    key = ROOT / "target" / name
    if not key.exists():
        key.parent.mkdir(exist_ok=True)
        make = ["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "EvolOS test only", "-f", key]
        subprocess.run(make, check=True)
    return key


def for_test() -> dict[str, str]:
    """What the build needs to trust the updates and the server of the tests."""
    public = make_key().with_suffix(".pub").read_text(encoding="utf-8").strip()
    root = (ROOT / "tests" / "certificates" / "root.pem").read_text(encoding="utf-8")
    return {TEST_KEY: public, TEST_ROOT: root}


def names_in(folder: Path) -> list[str]:
    """What belongs to a version. Models, settings and keys do not."""
    lines = (folder / LIST_FILE).read_text(encoding="utf-8").splitlines()
    return [line.split()[1] for line in lines if line.startswith("file ")]


def version(folder: Path, number: int, name: str) -> tuple[str, dict[str, bytes]]:
    """The list and the files of a folder, as another version."""
    names = names_in(folder)
    before = (folder / LIST_FILE).read_bytes()
    text = write_list(folder, names, number, name).read_text(encoding="utf-8")
    (folder / LIST_FILE).write_bytes(before)
    return text, {file: (folder / file).read_bytes() for file in names}


def whole(text: str, files: dict[str, bytes]) -> bytes:
    data = b"EvolOS version 1" + struct.pack("<I", len(text)) + text.encode()
    data = data.ljust(HEAD_BYTES, b"\0")
    for line in text.splitlines():
        if line.startswith("file "):
            data += files[line.split()[1]]
            data = data.ljust(-(-len(data) // PAGE) * PAGE, b"\0")
    return data


def record(base: bytes, counter: int, content: bytes) -> bytes:
    head = SAVED + base + struct.pack("<QI", counter, len(content))
    return (head + struct.pack("<I", zlib.crc32(head + content)) + content).ljust(512, b"\0")


def write_into(image: Path, name: str, data: bytes) -> None:
    """The file keeps its size."""
    with image.open("r+b") as file:
        volume = Volume(file)
        cluster, size = volume.find(SYSTEM, FOLDER, name)
        assert len(data) <= size
        for number, place in enumerate(volume.places(cluster)):
            part = data[number * PAGE : (number + 1) * PAGE]
            if not part:
                break
            file.seek(place)
            file.write(part)


def read_from(image: Path, *path: str) -> bytes | None:
    with image.open("rb") as file:
        volume = Volume(file)
        found = volume.find(SYSTEM, *path)
        return found and b"".join(volume.clusters(found[0]))[: found[1]]


def choose(image: Path, choice: str) -> None:
    base = hashlib.sha256(read_from(image, LIST_FILE)).digest()[:16]
    write_into(image, CHOICE, record(base, 1, choice.encode()).ljust(2 * PAGE, b"\0"))


def chosen(image: Path) -> str:
    """The newest choice on the stick."""
    file = read_from(image, FOLDER, CHOICE)
    copies = [file[start : start + 512] for start in (0, PAGE)]
    copies = [copy for copy in copies if copy.startswith(SAVED)]
    newest = max(copies, key=lambda copy: struct.unpack_from("<Q", copy, 32))
    length = struct.unpack_from("<I", newest, 40)[0]
    return newest[48 : 48 + length].decode()
