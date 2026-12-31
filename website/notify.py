"""Tells search engines which pages changed, through IndexNow (https://www.indexnow.org).

Only the workflow that publishes evolos.org needs this. It compares the pages that were online
before with the new ones, so nothing is sent if no page changed.
"""

import argparse
import json
import re
import sys
import urllib.error
import urllib.request
from pathlib import Path

from build import INDEX_KEY, SITE

SERVICE = "https://api.indexnow.org/indexnow"


def pages(folder: Path) -> dict[str, bytes]:
    """The pages that search engines may show, by address."""
    found = {}
    for file in folder.rglob("index.html"):
        content = file.read_bytes()
        if not re.search(rb'<meta name="robots" content="[^"]*noindex', content):
            path = file.parent.relative_to(folder).as_posix()
            found[f"{SITE}/" if path == "." else f"{SITE}/{path}/"] = content
    return found


def changes(before: Path, now: Path) -> list[str]:
    """New, changed and deleted pages."""
    old, new = pages(before), pages(now)
    return sorted(address for address in old.keys() | new.keys() if old.get(address) != new.get(address))


def send(addresses: list[str], service: str = SERVICE) -> int:
    host = SITE.removeprefix("https://")
    order = json.dumps({"host": host, "key": INDEX_KEY, "urlList": addresses}).encode()
    request = urllib.request.Request(service, order, {"Content-Type": "application/json; charset=utf-8"})
    with urllib.request.urlopen(request, timeout=30) as answer:
        return answer.status


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("before", type=Path, help="the pages that were online before")
    parser.add_argument("now", type=Path, help="the pages that are online now")
    chosen = parser.parse_args()
    addresses = changes(chosen.before, chosen.now)
    if not addresses:
        print("No page changed")
        return
    print("\n".join(addresses))
    try:
        print(f"IndexNow answers {send(addresses)} for {len(addresses)} pages")
    except urllib.error.URLError as problem:
        sys.exit(f"IndexNow did not take the pages: {problem}")


if __name__ == "__main__":
    main()
