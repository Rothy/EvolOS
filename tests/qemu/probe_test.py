"""Boots the kernel with cells that try to break out of their limits."""

import re
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))

from build import INTERPRETER, build_folder  # noqa: E402
from fat32 import write_image  # noqa: E402
from qemu import Guest  # noqa: E402

TIMEOUT = 300
# Copies memory for whoever asks.
EDU = ("-device", "edu,dma_mask=0xffffffff")
LIMITED = ("-device", "intel-iommu,intremap=on", *EDU)
STATES = {
    False: "devices can reach all memory: this PC has no Intel VT-d",
    True: "devices reach only the memory of their drivers",
}
REFUSED = ("may not write at", "may not read at", "may not interrupt the processor")


def run() -> None:
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        folder = Path(tmp) / "stick"
        folder.mkdir()
        build_folder(folder, {"MANAGER.ELF": "probe", "DRIVER.ELF": INTERPRETER})
        image = Path(tmp) / "stick.img"
        write_image(folder, image)
        for cores, devices in ((1, EDU), (4, EDU), (1, LIMITED), (4, LIMITED)):
            is_limited = devices is LIMITED
            guest = Guest(image, Path(tmp), memory_mib=512, cores=cores, devices=devices)
            try:
                guest.expect(STATES[is_limited], TIMEOUT)
                guest.expect("PROBE PASSED", TIMEOUT)
                guest.expect("ok device-", 1)
                if is_limited:
                    for refused in REFUSED:
                        guest.expect(refused, 1)
                guest.expect_power_off(20)
            except Exception as error:
                print(guest.output)
                sys.exit(f"ERROR with {cores} cores and {devices}: {error}")
            finally:
                guest.stop()
            failed = re.findall(r"end (program-\S+): Exited\(1\)", guest.output)
            named = re.findall(r"\[(program-\S+)\] the program failed: .*line \d+", guest.output)
            if failed != named:
                sys.exit(f"ERROR: only {named} of {failed} name their line")
            attempts = guest.output.count("] [manager] ok ")
            limit = "with" if is_limited else "without"
            print(f"OK: {attempts} attempts with {cores} cores {limit} VT-d harmed only the cell itself.")


if __name__ == "__main__":
    run()
