"""Downloads the programs that Wi-Fi cards need from their maker, see docs/adr/0066-wi-fi.md."""

import gzip
import hashlib
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIRMWARE = ROOT / "firmware"
REPOSITORY = "https://gitlab.com/kernel-firmware/linux-firmware"
# The last one with version 77 for all cards since the AX200.
REVISION = "fe666e9bba6ff276756a8ea02e8fb4393f0f5b2a"
LICENSE = "IWX.TXT"
# The name on the stick, the file in the repository and its SHA-256.
FILES = {
    LICENSE: (
        "LICENSES/LICENCE.iwlwifi-firmware",
        "16d5040c7cf851fc693b7542e20870935b99802533ea1bfd231c377a2305e5c5",
    ),
    "IWM3160.FW": (
        "intel/iwlwifi/iwlwifi-3160-17.ucode",
        "0e893c1ed74c3186047508e93442b2d71a07dd5fac00d9dbdb68f34407d7be14",
    ),
    "IWM3168.FW": (
        "intel/iwlwifi/iwlwifi-3168-29.ucode",
        "3afae7bf4bb5fbb83a895ec7ad097b9fd20b7d8794f405c2823cbea5284e65c3",
    ),
    "IWM7260.FW": (
        "intel/iwlwifi/iwlwifi-7260-17.ucode",
        "5d81a6003df0228a497ad27f916ba2c979614b4c439b0f45a5f2873dc0607fe8",
    ),
    "IWM7265.FW": (
        "intel/iwlwifi/iwlwifi-7265-17.ucode",
        "91f699308f102a9ed90217d813bfdb355464ece958a4f8ac96bba5e9d77fe870",
    ),
    "IWM7265D.FW": (
        "intel/iwlwifi/iwlwifi-7265D-29.ucode",
        "c52bcaa0595f64d5fb32b7db3dd4b832ea7bf78f1037bcafc19d9c0f5c5c617e",
    ),
    "IWXCC.FW": (
        "intel/iwlwifi/iwlwifi-cc-a0-77.ucode",
        "19db22bb74427b2be3490ea3dcd19f1a4f1821233c9bfdec822be5a10cf8d335",
    ),
    "IWXQUB.FW": (
        "intel/iwlwifi/iwlwifi-Qu-b0-hr-b0-77.ucode",
        "5e53c77a19f0cfabe039541bad814f90f47a6fec75ca6e3274610167c25897de",
    ),
    "IWXQUC.FW": (
        "intel/iwlwifi/iwlwifi-Qu-c0-hr-b0-77.ucode",
        "71bfd1f64299dcc32a6b3ff068a3b7c189f56a78d9d90add4b79cd463506700e",
    ),
    "IWXQUZ.FW": (
        "intel/iwlwifi/iwlwifi-QuZ-a0-hr-b0-77.ucode",
        "8f1b9bb98739a402d8414b7855b2c42256550ede329d06947d0f431f538dde77",
    ),
    "IWXTY.FW": (
        "intel/iwlwifi/iwlwifi-ty-a0-gf-a0-77.ucode",
        "fd8977dbfacfe50b8a6601479aa9ffd21d01e274e4a9efd13935dd9d667fd45b",
    ),
    "IWXTYP.FW": (
        "intel/iwlwifi/iwlwifi-ty-a0-gf-a0.pnvm",
        "1d9aaf7c2d5bae0cf974a2297164b220473e631bee5aca3453cc2a6959743799",
    ),
    "IWXSO.FW": (
        "intel/iwlwifi/iwlwifi-so-a0-gf-a0-77.ucode",
        "87590ea9535a8939fddb296bc7622f3a900f28f47b45cb4e435a2a1d5f496ccd",
    ),
    "IWXSOP.FW": (
        "intel/iwlwifi/iwlwifi-so-a0-gf-a0.pnvm",
        "7340883f82bf6151c7494b32c73aefc690817b1fd3f67c39fd54070ac8f30345",
    ),
    "IWXSOHR.FW": (
        "intel/iwlwifi/iwlwifi-so-a0-hr-b0-77.ucode",
        "bed4958236366c3c451b3ec994a56b2ad83c08d70e0a1eae42fb00f2eaabbcc8",
    ),
}
TIMEOUT = 60


def is_right(name: str) -> bool:
    file = FIRMWARE / name
    return file.exists() and hashlib.sha256(file.read_bytes()).hexdigest() == FILES[name][1]


def download(name: str) -> None:
    source, digest = FILES[name]
    url = f"{REPOSITORY}/-/raw/{REVISION}/{source}"
    try:
        with urllib.request.urlopen(url, timeout=TIMEOUT) as answer:
            content = answer.read()
    except (urllib.error.URLError, TimeoutError) as error:
        sys.exit(f"Cannot download {url}: {error}. The Wi-Fi cards of Intel need this file.")
    if hashlib.sha256(content).hexdigest() != digest:
        sys.exit(f"{url} is not the expected file. Please try again.")
    FIRMWARE.mkdir(exist_ok=True)
    (FIRMWARE / name).write_bytes(content)


def fetch() -> None:
    missing = [name for name in FILES if not is_right(name)]
    if missing:
        print(f"Downloading {len(missing)} files for Wi-Fi cards from {REPOSITORY}", flush=True)
    for name in missing:
        download(name)


def place(folder: Path) -> list[str]:
    """Puts all files into a folder and returns their names. The programs are packed, which saves more than half."""
    fetch()
    for name in FILES:
        content = (FIRMWARE / name).read_bytes()
        (folder / name).write_bytes(content if name == LICENSE else gzip.compress(content, 9, mtime=0))
    return list(FILES)


if __name__ == "__main__":
    fetch()
    print(f"The files are ready: {FIRMWARE}")
