"""Turns an issue that EvolOS wrote for somebody into an entry of the catalog.

`python3 tools/shared.py FOLDER` reads the event of GitHub Actions and writes
one file, or none if the issue holds no view that somebody may pass on.
Whether EvolOS can show the view is checked afterwards.
"""

import json
import os
import re
import sys
import unicodedata
from pathlib import Path

CATALOG = Path(__file__).resolve().parents[1] / "views" / "catalog" / "views"

# The sharing cell writes these.
MARKER = "<!-- evolos:view:1 -->"
CONSENT = (
    "I may pass this on and share it under the GPL 3 or later, as the "
    "[Developer Certificate of Origin](https://developercertificate.org) says."
)
BODY = re.compile(rf"{re.escape(MARKER)}\n.*?\n```json\n(.*?)\n```\n\n{re.escape(CONSENT)}\s*", re.DOTALL)

# As in sdk/views/src/ready.rs and views/catalog/src/lib.rs, in bytes.
LONGEST_ENTRY = 32 << 10
LONGEST_ABOUT = 200
LONGEST_WORD = 40
MOST_WORDS = 40
LONGEST_NAME = 32
FORBIDDEN_NAMES = ("", "none", "open")

LINE = 120


class Refused(Exception):
    """There is no view to pass on."""


def view_in(body: str) -> dict:
    found = BODY.fullmatch(body.replace("\r\n", "\n"))
    if not found:
        raise Refused("the issue does not look like one from EvolOS")
    try:
        view = json.loads(found[1])
    except (ValueError, RecursionError) as error:
        raise Refused(f"the view is no JSON: {error}") from None
    if not isinstance(view, dict) or not isinstance(view.get("title"), str):
        raise Refused("the view has no title")
    return view


def cut(text: str, most: int) -> str:
    """At most so many bytes, without half a letter at the end."""
    return text.encode()[:most].decode(errors="ignore").strip()


def words_of(title: str) -> list[str]:
    words = (cut(word, LONGEST_WORD) for word in re.findall(r"\w+", title.lower()))
    return list(dict.fromkeys(words))[:MOST_WORDS] or [cut(title, LONGEST_WORD)]


def name_for(title: str, number: int, taken: set[str]) -> str:
    plain = unicodedata.normalize("NFKD", title.casefold())
    plain = "".join(letter for letter in plain if not unicodedata.combining(letter))
    name = re.sub("[^a-z]+", "-", plain).strip("-")[:LONGEST_NAME].strip("-")
    if name not in FORBIDDEN_NAMES and name not in taken:
        return name
    # A name has no digits, so the number of the issue becomes letters.
    ending = "".join(chr(ord("a") + int(digit)) for digit in str(number))
    while True:
        start = (name or "view")[: LONGEST_NAME - 1 - len(ending)].strip("-")
        if f"{start}-{ending}" not in taken:
            return f"{start}-{ending}"
        ending += "x"


def written(value: object, indent: int = 0, used: int = 0) -> str:
    """JSON like the other entries: in one line where it fits."""
    line = json.dumps(value, ensure_ascii=False)
    if not isinstance(value, (dict, list)) or indent + used + len(line) <= LINE:
        return line
    inner = " " * (indent + 2)
    if isinstance(value, dict):
        names = [json.dumps(name, ensure_ascii=False) + ": " for name in value]
        parts = [name + written(part, indent + 2, len(name)) for name, part in zip(names, value.values())]
        start, end = "{}"
    else:
        parts = [written(part, indent + 2) for part in value]
        start, end = "[]"
    return f"{start}\n{inner}" + f",\n{inner}".join(parts) + f"\n{' ' * indent}{end}"


def entry_for(view: dict) -> bytes:
    title = "".join(letter if letter.isprintable() else " " for letter in view["title"])
    title = cut(" ".join(title.split()), LONGEST_ABOUT)
    if not title:
        raise Refused("the view has no title")
    entry = {"about": title, "words": words_of(title), "fill in": {}, "view": view}
    texts = (written(entry), json.dumps(entry, ensure_ascii=False, separators=(",", ":")))
    for text in texts:
        data = f"{text}\n".encode()
        if len(data) <= LONGEST_ENTRY:
            return data
    raise Refused("the view is too long")


def main() -> None:
    folder = Path(sys.argv[1])
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    issue = event["issue"]
    try:
        view = view_in(issue["body"] or "")
        data = entry_for(view)
    except (Refused, UnicodeEncodeError) as problem:
        print(f"Refused: {problem}")
        return
    taken = {file.stem for file in CATALOG.glob("*.json")}
    name = name_for(view["title"], issue["number"], taken)
    (folder / f"{name}.json").write_bytes(data)
    print(f"Wrote {name}.json")


if __name__ == "__main__":
    main()
