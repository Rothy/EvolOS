"""Pairs a device with EvolOS Embedded over a USB cable with an EvolOS.

EvolOS cannot pair by itself yet. This tool writes the device into the list on
the stick of EvolOS, and EvolOS into the list of the device.
"""

import argparse
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import ROOT, find_cargo, host_target  # noqa: E402
from run import KEPT  # noqa: E402

PORT = 48630


def addresses(text: str) -> list[str]:
    """Reads the answer of `cable wifi`."""
    found = re.search(r'^Wi-Fi: connected to ".*" as (.+), signal -?\d+ dBm$', text, re.MULTILINE)
    places = found[1].split(" and ") if found else []
    # The one of IPv6 first, because it never changes.
    places.sort(key=lambda place: ":" not in place)
    return [f"[{place}]:{PORT}" if ":" in place else f"{place}:{PORT}" for place in places]


def device_key(text: str) -> str | None:
    """Reads the answer of `cable owners`."""
    found = re.search(r"^Key of the device: ([0-9a-f]{64})$", text, re.MULTILINE)
    return found[1] if found else None


def run(*arguments: str) -> str:
    command = [
        find_cargo(), "run", "--quiet", "--release", "--locked", "--target", host_target(), *arguments,
    ]
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
    if result.returncode:
        sys.exit(result.returncode)
    return result.stdout.strip()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("name", help="what EvolOS calls the device")
    parser.add_argument("--port", required=True, help="where the device is connected, such as COM6")
    parser.add_argument("--stick", type=Path, help="the stick of EvolOS, such as F:\\. Without it, the one of run.py --keep")
    parser.add_argument("--owner", default="EvolOS", help="what the device calls this EvolOS")
    parser.add_argument("--rights", default="observe,control,develop", help="what the device lets this EvolOS do")
    options = parser.parse_args()

    saved = options.stick / "EVOLOS" / "SAVED" if options.stick else KEPT
    file = saved / "DEVICES.DAT"
    if not file.exists():
        sys.exit(f"{file} is missing. Start EvolOS once and turn it off.")

    def cable(*arguments: str) -> str:
        return run("--package", "evolos-cable", "--", "--port", options.port, *arguments)

    def paired(*arguments: str) -> str:
        return run("--package", "evolos-devices", "--example", "pair", "--", str(file), *arguments)

    own = paired()
    key = device_key(cable("owners"))
    places = addresses(cable("wifi"))
    if not key:
        sys.exit("The device has no key yet. Try again in a moment.")
    if not places:
        sys.exit("The device has no network. Connect it with: cable wifi join NETWORK")
    print(paired(options.name, key, *places))
    cable("owners", "add", options.owner, own, options.rights)
    cable("publishers", "add", options.owner, paired("publisher"))
    print(f"The device accepts this EvolOS with the rights {options.rights}.")


if __name__ == "__main__":
    main()
