"""Turns an issue that EvolOS wrote for somebody into files of the repository.

`python3 tools/shared.py FOLDER` reads the event of GitHub Actions and writes
one file or folder, or nothing if the issue holds nothing that somebody may pass
on. A view gets the same form as in `views/catalog`:

- `views/NAME.json`: a view as one JSON object
- `views/NAME/`: a view in parts, one file for each
- `elements/NAME/`, `processes/NAME/`: parts without a view

A driver gets the same form as in `drivers`: `usb/NAME/` or `pci/NAME/`.

What is written is only data here. Whether EvolOS can use it is checked
afterwards.
"""

import json
import os
import re
import sys
import tomllib
import unicodedata
from pathlib import Path

from build import INTERPRETER, SERVICES

ROOT = Path(__file__).resolve().parents[1]
CATALOG = ROOT / "views" / "catalog"
DRIVERS = ROOT / "drivers"

# The sharing cell writes these.
ONE_JSON = "<!-- evolos:view:1 -->"
IN_PARTS = "<!-- evolos:view:2 -->"
DRIVER = "<!-- evolos:driver:1 -->"
HEAD = "\n\nBuilt with EvolOS and shared by the person who signed in.\n\n"
CONSENT = (
    "I may pass this on and share it under the GPL 3 or later, as the "
    "[Developer Certificate of Origin](https://developercertificate.org) says."
)
BLOCK = re.compile(r"(`{3,})(json|js|toml|md)\n(.*?)\n\1\n\n", re.DOTALL)
SECTION = re.compile(r"## (?:(View)|Element `([A-Za-z0-9_-]{1,40})`|(Processes)|(Abilities))\n\n")
ABILITY = re.compile(r"- `([A-Za-z0-9_-]{1,40})`\n")

# As in sdk/views/src/ready.rs and views/catalog/src/lib.rs, in bytes.
LONGEST_ENTRY = 32 << 10
LONGEST_PARTS = 64 << 10
LONGEST_ABOUT = 200
LONGEST_WORD = 40
MOST_WORDS = 40
LONGEST_NAME = 32
# Windows takes the last four for devices.
FORBIDDEN_NAMES = ("", "none", "open", "con", "prn", "aux", "nul")
DEVICE = re.compile("con|prn|aux|nul|com[0-9]|lpt[0-9]", re.IGNORECASE)

# As sdk/driver-files writes them. A driver cannot ask for anything else.
DRIVER_FILES = ("driver.toml", "program.js", "SOURCES.md", "REPORT.md")
MANIFEST = re.compile(
    r'name = "([a-z][a-z0-9-]{0,31})"\n'
    r'memory_mib = 16\nrights = \["device"(, "device-memory")?\]\nprovides = \[\]\n\n'
    r'\[\[match\]\]\nbus = "(?(2)(pci)|(usb))"\nvendor = "([0-9a-f]{4})"\ndevice = "([0-9a-f]{4})"\n'
    r'status = "(tested|untested)"'
)
SOURCES = re.compile(
    r"# Sources\n\nA model wrote the program in the workshop of EvolOS from "
    r"(?:these documents:\n\n(?:- \S[^\n]*\n)+|what it knows, without documents\.\n)"
    r"\n## How the device works\n\n\s*\S.*",
    re.DOTALL,
)
REPORT = re.compile(
    r"# Report\n\n- \*\*Device:\*\* `[^`\n]{1,64}`\n- \*\*Id:\*\* `([0-9a-f]{4}):([0-9a-f]{4})`\n"
    r"- \*\*EvolOS:\*\* ([0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5})\n- \*\*Result:\*\* (.+)"
)
RESULTS = {
    "tested": "A person used this driver with this device and confirmed that it works.",
    "untested": "Nobody has confirmed yet that it works.",
}
# In bytes.
LONGEST_PROGRAM = 64 << 10
LONGEST_SOURCES = 32 << 10

LINE = 120


class Refused(Exception):
    """There is nothing to pass on."""


def read(text: str, what: str) -> dict:
    try:
        value = json.loads(text)
    except (ValueError, RecursionError) as error:
        raise Refused(f"{what} is no JSON: {error}") from None
    if not isinstance(value, dict):
        raise Refused(f"{what} is no object")
    return value


def titled(view: dict) -> dict:
    if not isinstance(view.get("title"), str):
        raise Refused("the view has no title")
    return view


def check_letters(text: str) -> None:
    """Nobody can check what nobody sees, or what looks different from what it is."""
    for letter in text:
        if letter not in "\n\t" and unicodedata.category(letter) in ("Cc", "Cf", "Cs", "Co", "Zl", "Zp"):
            raise Refused(f"there is the invisible letter {ord(letter):04x}")


def between(body: str, marker: str) -> str:
    start, end = marker + HEAD, CONSENT
    body = body.replace("\r\n", "\n").rstrip()
    if len(body) < len(start) + len(end) or not body.startswith(start) or not body.endswith(end):
        raise Refused("the issue does not look like one from EvolOS")
    return body[len(start) : -len(end)]


def block(text: str, at: int, language: str) -> tuple[str, int]:
    found = BLOCK.match(text, at)
    if not found or found[2] != language or re.search(rf"^\s*{found[1]}", found[3], re.MULTILINE):
        raise Refused("a part has no block of its own")
    return found[3], found.end()


def view_in(text: str) -> dict:
    content, end = block(text, 0, "json")
    if end != len(text):
        raise Refused("there is something around the view")
    return titled(read(content, "the view"))


def parts_in(text: str) -> dict:
    """The parts under the names that `Parts::files` gives them."""
    parts: dict = {}
    at = 0
    while at < len(text):
        found = SECTION.match(text, at)
        if not found:
            raise Refused("there is something between the parts")
        at = found.end()
        if found[1]:
            path = "view.json"
            content, at = block(text, at, "json")
            part = titled(read(content, "the view"))
        elif found[2]:
            path = f"elements/{found[2]}.json"
            content, at = block(text, at, "json")
            part = read(content, f"the element {found[2]}")
            if DEVICE.fullmatch(found[2]):
                raise Refused(f"no file can have the name {found[2]}")
        elif found[3]:
            path = "processes.js"
            part, at = block(text, at, "js")
        else:
            path, part = "abilities.json", []
            while ability := ABILITY.match(text, at):
                part.append(ability[1])
                at = ability.end()
            if not part or text[at : at + 1] != "\n":
                raise Refused("the list of abilities is broken")
            at += 1
        if path.lower() in (one.lower() for one in parts):
            raise Refused(f"{path} is there twice")
        parts[path] = part
    if not any(path != "abilities.json" for path in parts):
        raise Refused("there are no parts")
    return parts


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


def about(view: dict) -> dict:
    title = "".join(letter if letter.isprintable() else " " for letter in view["title"])
    title = cut(" ".join(title.split()), LONGEST_ABOUT)
    if not title:
        raise Refused("the view has no title")
    return {"about": title, "words": words_of(title)}


def entry_for(view: dict) -> bytes:
    entry = {**about(view), "fill in": {}, "view": view}
    texts = (written(entry), json.dumps(entry, ensure_ascii=False, separators=(",", ":")))
    check_letters(texts[0])
    for text in texts:
        data = f"{text}\n".encode()
        if len(data) <= LONGEST_ENTRY:
            return data
    raise Refused("the view is too long")


def files_for(parts: dict) -> dict[str, bytes]:
    if "view.json" in parts:
        parts = {"about.json": about(parts["view.json"]), **parts}
    texts = {path: part if path == "processes.js" else written(part) for path, part in parts.items()}
    for text in texts.values():
        check_letters(text)
    files = {path: f"{text}\n".encode() for path, text in texts.items()}
    if sum(map(len, files.values())) > LONGEST_PARTS:
        raise Refused("the parts are too long")
    return files


def title_of(parts: dict) -> tuple[str, str]:
    """The folder of the catalog, and what the parts are called."""
    if "view.json" in parts:
        return "views", parts["view.json"]["title"]
    elements = [Path(path).stem for path in parts if path.startswith("elements/")]
    if elements:
        return "elements", elements[0]
    found = re.search(r"^function (\w+)", parts["processes.js"], re.MULTILINE)
    # `newGame` is two words.
    name = re.sub(r"(?<=[a-z])(?=[A-Z])", " ", found[1]) if found else ""
    return "processes", name


def contribution(body: str) -> tuple[str, str, dict[str, bytes] | bytes]:
    if body.startswith(IN_PARTS):
        parts = parts_in(between(body, IN_PARTS))
        return *title_of(parts), files_for(parts)
    view = view_in(between(body, ONE_JSON))
    return "views", view["title"], entry_for(view)


def driver_in(text: str) -> tuple[str, str, dict[str, str]]:
    """The bus and the name of a driver, and its files."""
    files = {}
    at = 0
    for path in DRIVER_FILES:
        section = f"## `{path}`\n\n"
        if not text.startswith(section, at):
            raise Refused(f"{path} is not where it belongs")
        files[path], at = block(text, at + len(section), path.rsplit(".")[-1])
        check_letters(files[path])
    if at != len(text):
        raise Refused("there is something after the driver")
    manifest = MANIFEST.fullmatch(files["driver.toml"])
    if not manifest:
        raise Refused("driver.toml says something else than EvolOS writes")
    name, _, pci, usb, vendor, product, status = manifest.groups()
    if not SOURCES.fullmatch(files["SOURCES.md"]):
        raise Refused("SOURCES.md does not say how the driver was made")
    report = REPORT.fullmatch(files["REPORT.md"])
    if not report or report.group(1, 2, 4) != (vendor, product, RESULTS[status]):
        raise Refused("the report is not about this driver")
    if not files["program.js"].strip():
        raise Refused("there is no program")
    for path, longest in (("program.js", LONGEST_PROGRAM), ("SOURCES.md", LONGEST_SOURCES)):
        if len(files[path].encode()) > longest:
            raise Refused(f"{path} is too long")
    return pci or usb, name, files


def taken_by_drivers() -> set[str]:
    files = list(DRIVERS.glob("*/*/driver.toml"))
    names = {tomllib.loads(file.read_text(encoding="utf-8"))["name"] for file in files}
    return names | {file.parent.name for file in files} | {*SERVICES, INTERPRETER}


def driver_name(name: str, number: int, taken: set[str]) -> str:
    name = name.rstrip("-")
    if name not in taken and not DEVICE.fullmatch(name):
        return name
    ending = str(number)
    while True:
        longer = f"{name[: LONGEST_NAME - 1 - len(ending)].rstrip('-')}-{ending}"
        if longer not in taken:
            return longer
        ending += "x"


def driver_files(body: str, number: int) -> dict[str, bytes]:
    bus, wanted, files = driver_in(between(body, DRIVER))
    name = driver_name(wanted, number, taken_by_drivers())
    files["driver.toml"] = files["driver.toml"].replace(f'"{wanted}"', f'"{name}"', 1)
    return {f"{bus}/{name}/{path}": f"{text}\n".encode() for path, text in files.items()}


def catalog_files(body: str, number: int) -> dict[str, bytes]:
    kind, title, content = contribution(body)
    taken = {file.stem for file in (CATALOG / kind).glob("*")}
    name = name_for(title, number, taken)
    if isinstance(content, bytes):
        return {f"{kind}/{name}.json": content}
    return {f"{kind}/{name}/{path}": data for path, data in content.items()}


def main() -> None:
    target = Path(sys.argv[1])
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    issue = event["issue"]
    body = issue["body"] or ""
    make = driver_files if body.startswith(DRIVER) else catalog_files
    try:
        files = make(body, issue["number"])
    except (Refused, UnicodeEncodeError) as problem:
        print(f"Refused: {problem}")
        return
    for path, data in files.items():
        file = target / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(data)
    print(f"Wrote {len(files)} files")


if __name__ == "__main__":
    main()
