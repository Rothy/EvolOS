"""Makes small versions of the pictures of the website, with the picture service of APIzone.

Only the person who publishes the website needs this. Without the small versions, the build
takes the pictures as they are. Each picture is sent once: the versions are kept under the
checksum of the picture, so only new and changed pictures are sent again.
"""

import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

TARGET = Path(__file__).resolve().parent.parent / "target" / "website"
STORE = TARGET / "pictures"
SERVICE = "https://api.apizone.eu"
VERSION = "2026-10-10"
PROFILE = "hero-wide@1"
LARGEST = 4 * 1024 * 1024
# The service takes 30 orders a minute from us.
PAUSE = 2


def place(picture: bytes, store: Path = STORE) -> Path:
    return store / hashlib.sha256(picture).hexdigest()[:16]


def versions(file: Path, store: Path = STORE) -> dict[int, Path]:
    """The small versions of a picture by width, or none if they would save nothing."""
    picture = file.read_bytes()
    found = {int(version.stem): version for version in place(picture, store).glob("*.webp")}
    if not found or found[max(found)].stat().st_size >= len(picture):
        return {}
    return dict(sorted(found.items()))


def make(picture: bytes, key: str, secret: str, store: Path = STORE, service: str = SERVICE) -> int:
    """Asks for the versions of one picture and keeps them. Returns their number."""
    goal = place(picture, store)
    request = urllib.request.Request(
        f"{service}/images/derivatives?api-version={VERSION}",
        json.dumps({"content": base64.b64encode(picture).decode(), "profile": PROFILE, "formats": ["webp"]}).encode(),
        {
            "Authorization": "Basic " + base64.b64encode(f"{key}:{secret}".encode()).decode(),
            "Content-Type": "application/json",
            "Idempotency-Key": f"website-{os.urandom(16).hex()}",
        },
    )
    with urllib.request.urlopen(request, timeout=90) as answer:
        made = json.load(answer)["variants"]
    # They get their name only when all are there, so that a broken run leaves nothing half done.
    half = goal.with_suffix(".half")
    shutil.rmtree(half, ignore_errors=True)
    half.mkdir(parents=True)
    for version in made:
        content = base64.b64decode(version["content"], validate=True)
        if content[:4] != b"RIFF" or content[8:12] != b"WEBP":
            sys.exit("The service sent something that is not a WebP picture")
        (half / f"{int(version['width'])}.webp").write_bytes(content)
    half.rename(goal)
    return len(made)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--go", action="store_true", help="send the pictures; without it, only say which ones")
    chosen = parser.parse_args()
    files = sorted((TARGET / "site" / "images").glob("*.png"))
    if not files:
        sys.exit("Build the website first: python website/build.py")
    new = [file for file in files if not place(file.read_bytes()).exists()]
    print(f"{len(files)} pictures, {len(new)} without small versions")
    if not chosen.go:
        print("\n".join(file.name for file in new))
        return
    key, secret = os.environ.get("APIZONE_KEY_ID", ""), os.environ.get("APIZONE_SECRET", "")
    if not key or not secret:
        sys.exit("Set APIZONE_KEY_ID and APIZONE_SECRET")
    for file in new:
        picture = file.read_bytes()
        if len(picture) > LARGEST:
            print(f"{file.name}: larger than 4 MB, stays as it is")
            continue
        try:
            print(f"{file.name}: {make(picture, key, secret)} versions", flush=True)
            time.sleep(PAUSE)
        except urllib.error.HTTPError as error:
            code = re.search(r'"code"\s*:\s*"(\w+)"', error.read().decode(errors="replace"))
            sys.exit(f"{file.name}: the service answered {error.code} {code[1] if code else ''}")
    print("Build the website again to use them")


if __name__ == "__main__":
    main()
