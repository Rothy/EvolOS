"""Lists small drivers and signs them with a key that is made for this test only."""

import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tests")]

import drivers  # noqa: E402
import release  # noqa: E402
from release_test import ends, make_key  # noqa: E402
from shared import RESULTS  # noqa: E402

ABOUT = """name = "{name}"
memory_mib = 16
rights = [{rights}]
provides = []
{more}
[[match]]
bus = "{bus}"
vendor = "{vendor}"
device = "{device}"
status = "{status}"
"""
REPORT = "# Report\n\n- **Device:** `Reader`\n- **Id:** `{vendor}:{device}`\n- **EvolOS:** 0.2.0\n- **Result:** {result}\n"


def make_driver(
    folder: Path,
    name: str,
    device: str,
    status: str = "tested",
    more: str = "",
    program: str = "go();\n",
    bus: str = "usb",
    vendor: str = "08e6",
) -> Path:
    driver = folder / name
    driver.mkdir(parents=True)
    rights = '"device", "device-memory"' if bus == "pci" else '"device"'
    about = ABOUT.format(name=name, rights=rights, bus=bus, vendor=vendor, device=device, status=status, more=more)
    (driver / "driver.toml").write_text(about, encoding="utf-8")
    report = REPORT.format(vendor=vendor, device=device, result=RESULTS[status])
    (driver / "REPORT.md").write_text(report, encoding="utf-8")
    # As Git writes it on Windows.
    (driver / "program.js").write_text(program, encoding="utf-8", newline="\r\n")
    return driver


def the_list_says_what_the_folders_say(folder: Path) -> None:
    make_driver(folder, "reader", "4433", more="version = 2\ninterface = 3\n")
    make_driver(folder, "lamp", "0001", "untested")
    controller = folder / "xhci"
    controller.mkdir()
    about = 'name = "usb"\n[[match]]\nbus = "pci"\nstatus = "tested"\n'
    (controller / "driver.toml").write_text(about, encoding="utf-8")
    found = drivers.drivers_in(folder)
    assert [(driver.file, driver.program) for driver in found] == [("lamp-1.js", b"go();\n"), ("reader-2.js", b"go();\n")]
    text = drivers.list_text(found, 7)
    lines = text.splitlines()
    assert lines[:3] == ["EvolOS drivers 1", "number 7", "publisher EvolOS"]
    assert lines[3:9] == ["driver lamp", "version 1", "interface 1", "usb 08e6:0001", "rights device", "untested"]
    assert lines[10:16] == ["driver reader", "version 2", "interface 3", "usb 08e6:4433", "rights device", "tested 0.2.0"]
    assert lines[9] == lines[16] and lines[9].startswith("file 6 ") and len(lines[9].split()[2]) == 64


def a_driver_for_a_device_inside_the_pc_says_so(folder: Path) -> None:
    make_driver(folder / "pci", "card", "8139", bus="pci", vendor="10ec")
    # The same numbers at USB are another device.
    make_driver(folder / "usb", "adapter", "8139", vendor="10ec")
    both = [driver for bus in drivers.BUSES for driver in drivers.drivers_in(folder / bus, bus)]
    lines = drivers.list_text(both, 1).splitlines()
    assert "usb 10ec:8139" in lines and "pci 10ec:8139" in lines
    card = lines.index("driver card")
    assert lines[card + 3 : card + 5] == ["pci 10ec:8139", "rights device device-memory"]
    make_driver(folder / "usb", "card", "0001")
    both = [driver for bus in drivers.BUSES for driver in drivers.drivers_in(folder / bus, bus)]
    assert "the name card" in ends(drivers.list_text, both, 1)


def a_driver_that_says_too_much_is_not_listed(folder: Path) -> None:
    claims = make_driver(folder / "claims", "reader", "4433", "untested")
    about = claims / "driver.toml"
    about.write_text(about.read_text(encoding="utf-8").replace("untested", "tested"), encoding="utf-8")
    assert "do not say the same" in ends(drivers.driver_in, claims)
    another = "[[match]]\nbus = \"usb\"\nvendor = \"08e6\"\ndevice = \"0002\"\nstatus = \"tested\"\n"
    several = make_driver(folder / "several", "reader", "4433", more=another)
    assert "only for one" in ends(drivers.driver_in, several)
    long = make_driver(folder / "long", "reader", "4433", program="x" * (drivers.LONGEST_PROGRAM + 1))
    assert "at most 60 KiB" in ends(drivers.driver_in, long)
    make_driver(folder / "twice", "one", "4433")
    make_driver(folder / "twice", "two", "4433")
    assert "08e6:4433" in ends(drivers.list_text, drivers.drivers_in(folder / "twice"), 1)


def a_list_never_goes_back(folder: Path) -> None:
    def text(number: int, version: int, program: str) -> str:
        place = folder / f"{number}-{version}-{program}"
        make_driver(place, "lamp", "0001")
        make_driver(place, "reader", "4433", more=f"version = {version}\n", program=program)
        return drivers.list_text(drivers.drivers_in(place), number)

    before = text(3, 1, "old()")
    assert set(drivers.programs(before)) == {"lamp-1.js", "reader-1.js"}
    drivers.check_next(before, text(4, 1, "old()"))
    drivers.check_next(before, text(5, 2, "new()"))
    assert "number 3" in ends(drivers.check_next, before, text(3, 2, "new()"))
    assert "reader-1.js" in ends(drivers.check_next, before, text(6, 1, "new()"))


def a_signature_counts_only_for_drivers(folder: Path) -> None:
    key, public = make_key(folder, "maintainer")
    make_driver(folder / "usb", "reader", "4433")
    found = drivers.drivers_in(folder / "usb")
    file = folder / drivers.LIST_FILE
    file.write_text(drivers.list_text(found, 1), encoding="utf-8", newline="\n")
    signed = release.sign(file, key, public, drivers.PURPOSE)
    assert signed.startswith(file.read_bytes() + b"-----BEGIN SSH SIGNATURE-----\n")
    assert signed != release.sign(file, key, public)
    files = drivers.write(folder / "publish", found, signed)
    assert [file.name for file in files] == ["reader-1.js", drivers.LIST_FILE], "the list has to come last"
    assert files[1].read_bytes() == signed


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        the_list_says_what_the_folders_say(Path(tmp) / "good")
        a_driver_for_a_device_inside_the_pc_says_so(Path(tmp) / "inside")
        a_driver_that_says_too_much_is_not_listed(Path(tmp) / "bad")
        a_list_never_goes_back(Path(tmp) / "next")
        a_signature_counts_only_for_drivers(Path(tmp))
    assert drivers.number() > 0
    print("OK: drivers are listed as their folders say, and signed only as drivers.")
