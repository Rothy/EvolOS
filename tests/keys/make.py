"""Makes the files with keys for the tests. Needs `pip install pykeepass`.

The keys in them are worthless, and the passphrase of all is in this file.
"""

from pathlib import Path

from construct import Container
from pykeepass import create_database

PASSPHRASE = "correct horse \u00e4"
AES_KDF = bytes.fromhex("c9d9f39a628a4460bf740d08c18a4fea")
ARGON2ID = bytes.fromhex("9e298b1956db4773b23dfc3ec6f0a1e6")
CIPHERS = {"aes": "aes256", "chacha": "chacha20"}


def field(kind, name, data):
    return Container(type=kind, key=name, value=data, next_byte=0xFF)


def make(path, cipher, kdf, has_project=False, has_wifi=False):
    path.unlink(missing_ok=True)
    book = create_database(str(path), password=PASSPHRASE)
    top = book.root_group
    book.add_entry(top, "Bank", "me", "secret", url="https://bank.example")
    mistral = book.add_entry(top, "Mistral", "old-model", "old-key", url="https://api.mistral.ai")
    mistral.save_history()
    mistral.username = "mistral-large-latest, small & <quick>"
    mistral.password = "mistral-key"
    group = book.add_group(top, "Work")
    address = "https://evolos.services.ai.azure.com"
    book.add_entry(group, "Foundry", "my-deployment", "foundry-key", url=address)
    if has_project:
        address = "https://evolos.services.ai.azure.com/api/projects/two"
        book.add_entry(group, "Project", "two", "project-key", url=address)
    if has_wifi:
        address = "wifi://devices"
        book.add_entry(group, "For devices", "Home", "password for devices", url=address)
        book.add_entry(group, "Home", "Home", "password of the PC", url="wifi:")
        book.add_entry(group, "Garage", "Garage", "password of the garage", url=address)
    old = book.add_entry(top, "Old", "gone", "gone-key", url="https://api.mistral.ai/")
    book.trash_entry(old)

    head = book.kdbx.header.value.dynamic_header
    head.cipher_id.data = CIPHERS[cipher]
    head.encryption_iv.data = bytes(range(16 if cipher == "aes" else 12))
    parameters = head.kdf_parameters.data.dict
    if kdf == "aes":
        salt = parameters["S"]
        parameters.clear()
        parameters["$UUID"] = field(0x42, "$UUID", AES_KDF)
        parameters["R"] = field(0x05, "R", 1000)
        parameters["S"] = salt
    else:
        parameters["M"].value = 64 * 1024
        parameters["I"].value = 2
        parameters["P"].value = 2
        if kdf == "argon2id":
            parameters["$UUID"].value = ARGON2ID
    last = list(parameters)[-1]
    for name, entry in parameters.items():
        entry.next_byte = 0x00 if name == last else 0xFF
    book.save()


def make_one_wifi(path):
    """For the scenes in tests/qemu/arriving.py. Any keyboard can type its passphrase."""
    path.unlink(missing_ok=True)
    book = create_database(str(path), password="correct horse")
    book.add_entry(book.root_group, "Wi-Fi", "Harbour", "sevengreenboats", url="wifi:")
    parameters = book.kdbx.header.value.dynamic_header.kdf_parameters.data.dict
    parameters["M"].value = 64 * 1024
    parameters["I"].value = 2
    parameters["P"].value = 2
    book.save()


here = Path(__file__).parent
make_one_wifi(here / "one-wifi.kdbx")
make(here / "aes-argon2d.kdbx", "aes", "argon2d")
make(here / "chacha-argon2id.kdbx", "chacha", "argon2id")
make(here / "aes-aes.kdbx", "aes", "aes")
make(here / "with-project.kdbx", "chacha", "argon2id", has_project=True)
make(here / "with-wifi.kdbx", "aes", "argon2d", has_wifi=True)
