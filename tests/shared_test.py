"""Gives issues to `tools/shared.py`, as EvolOS and as strangers write them, and
lets EvolOS draw what comes out."""

import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

from build import find_cargo, host_target  # noqa: E402
from shared import (  # noqa: E402
    CATALOG,
    CONSENT,
    DRIVER,
    HEAD,
    IN_PARTS,
    LONGEST_ENTRY,
    LONGEST_PARTS,
    LONGEST_PROGRAM,
    LONGEST_SOURCES,
    ONE_JSON,
    RESULTS,
    driver_name,
    name_for,
    taken_by_drivers,
)

WORK = ROOT / "target" / "shared-test"
NAME = re.compile("[a-z-]{1,32}")


def view(title: object = "Counts sheep", text: str = "x") -> dict:
    return {"title": title, "values": {"count": 1}, "content": [{"counter": "count"}, {"text": text}]}


def block(language: str, content: str, fence: str = "```") -> str:
    return f"{fence}{language}\n{content}\n{fence}\n\n"


def body(content: str) -> str:
    return f"{ONE_JSON}{HEAD}{block('json', content)}{CONSENT}\n"


VIEW = "## View\n\n" + block("json", json.dumps({"title": "Fair Teams", "content": [{"element": "chip"}]}))
CHIP = "## Element `chip`\n\n" + block("json", '{"size": [9, 9], "content": []}')
CODE = "// Mixes them.\nfunction newRound(all) {\n  return `${all}`;\n}"
PROCESSES = "## Processes\n\n" + block("js", CODE)
ABILITIES = "## Abilities\n\n- `time`\n- `random`\n\n"


def in_parts(*sections: str) -> str:
    return f"{IN_PARTS}{HEAD}{''.join(sections)}{CONSENT}"


def check_same_text() -> None:
    """EvolOS writes the text around the parts in Rust, and `shared.py` reads it."""
    sharing = ROOT / "services" / "sharing" / "src"
    for source, texts in (
        (sharing / "contribution.rs", (ONE_JSON, IN_PARTS, HEAD, CONSENT)),
        (sharing / "contribution" / "driver.rs", (DRIVER,)),
        (ROOT / "sdk" / "driver-files" / "src" / "lib.rs", RESULTS.values()),
    ):
        written = re.sub(r"\\\n\s*", "", source.read_text(encoding="utf-8"))
        for text in texts:
            assert f'"{text}"' in written, text


def run(text: str | None, number: int = 107) -> dict[str, bytes]:
    """The files that an issue becomes, under their paths in the catalog or in `drivers`."""
    folder = WORK / "shared"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    event = WORK / "event.json"
    event.write_text(json.dumps({"issue": {"number": number, "body": text}}), encoding="utf-8")
    script = [sys.executable, str(ROOT / "tools" / "shared.py"), str(folder)]
    subprocess.run(script, env={**os.environ, "GITHUB_EVENT_PATH": str(event)}, stdout=subprocess.DEVNULL, check=True)
    assert len(list(folder.glob("*/*"))) <= 1
    files = [file for file in folder.rglob("*") if file.is_file()]
    return {file.relative_to(folder).as_posix(): file.read_bytes() for file in files}


def entry(shared: dict, name: str) -> dict:
    files = run(body(json.dumps(shared)))
    assert list(files) == [f"views/{name}.json"] and NAME.fullmatch(name), files
    [data] = files.values()
    assert len(data) <= LONGEST_ENTRY
    made = json.loads(data)
    assert list(made) == ["about", "words", "fill in", "view"] and made["view"] == shared
    assert 1 <= len(made["about"].encode()) <= 200 and 1 <= len(made["words"]) <= 40
    assert all(1 <= len(word.encode()) <= 40 for word in made["words"])
    return made


def check_names() -> None:
    made = entry(view("Counts  sheep,\n sheep"), "counts-sheep-sheep")
    assert (made["about"], made["words"]) == ("Counts sheep, sheep", ["counts", "sheep"])
    assert entry(view("Größe der Kühe"), "grosse-der-kuhe")["words"] == ["größe", "der", "kühe"]
    entry(view("Tip"), "tip-bah")
    entry(view("None"), "none-bah")
    entry(view("Aux"), "aux-bah")
    entry(view("羊 1 2 3"), "view-bah")
    entry(view("🐑"), "view-bah")
    entry(view("sheep " * 100), "sheep-sheep-sheep-sheep-sheep-sh")
    entry(view("ä" * 300), "a" * 32)
    entry(view("../../.github/workflows/x"), "github-workflows-x")
    assert entry(view("safe\x07 title"), "safe-title")["about"] == "safe title"
    # The longest that EvolOS sends, see `LONGEST` in sdk/views/src/share.rs.
    long = view(" ".join(f"{chr(97 + part % 26) * 38}ä" for part in range(50)))
    rest = (30 << 10) - len(json.dumps(long, ensure_ascii=False, separators=(",", ":")).encode())
    long["content"][1]["text"] = "x" * (rest + 1)
    entry(long, "a" * 32)

    assert name_for("Tip", 107, {"tip", "tip-bah"}) == "tip-bahx"


def check_refusals() -> None:
    good = json.dumps(view())
    assert run(body(good).replace("\n", "\r\n"))
    assert run(body(json.dumps(view(text="```"))))
    for text in (
        None,
        "",
        "Something else",
        body(good).replace(CONSENT, ""),
        body(good).replace(ONE_JSON, IN_PARTS),
        body(good).replace(ONE_JSON, "<!-- evolos:view:3 -->"),
        " " + body(good),
        body(good) + "And more",
        body(good).replace("```json", "```"),
        body(""),
        body("[1]"),
        body(good[:-1]),
        body("[" * 100_000),
        body("9" * 10_000),
        body(json.dumps(view(title=7))),
        body(json.dumps(view(title=" \n"))),
        body(json.dumps(view(text="\ud800"))),
        body(json.dumps(view(text="x" * LONGEST_ENTRY))),
        body(json.dumps(view(text="a\u202eb"))),
        body(json.dumps(view(title="a\u200bb"))),
    ):
        assert run(text) == {}, text and text[:200]


def check_parts() -> None:
    files = run(in_parts(VIEW, CHIP, PROCESSES, ABILITIES).replace("\n", "\r\n"))
    folder = "views/fair-teams"
    names = ["abilities.json", "about.json", "elements/chip.json", "processes.js", "view.json"]
    assert sorted(files) == [f"{folder}/{name}" for name in names], list(files)
    about = json.loads(files[f"{folder}/about.json"])
    assert about == {"about": "Fair Teams", "words": ["fair", "teams"]}
    assert files[f"{folder}/processes.js"].decode() == f"{CODE}\n"
    assert json.loads(files[f"{folder}/abilities.json"]) == ["time", "random"]

    alone = run(in_parts(CHIP, ABILITIES))
    assert sorted(alone) == ["elements/chip/abilities.json", "elements/chip/elements/chip.json"]
    assert list(run(in_parts(PROCESSES))) == ["processes/new-round/processes.js"]
    longer = "## Processes\n\n" + block("js", "f(`\n```\n`)", "````")
    assert run(in_parts(longer)) == {"processes/view-bah/processes.js": b"f(`\n```\n`)\n"}


def check_refused_parts() -> None:
    long = "x" * LONGEST_PARTS
    for sections in (
        [],
        [ABILITIES],
        ["Hello\n\n", PROCESSES],
        [PROCESSES, "Hello\n\n"],
        [PROCESSES, PROCESSES],
        [CHIP, CHIP.replace("`chip`", "`Chip`")],
        [CHIP.replace("`chip`", "`../chip`")],
        [CHIP.replace("`chip`", "`a/b`")],
        [CHIP.replace("`chip`", "`Con`")],
        [CHIP.replace("`chip`", "``")],
        [CHIP.replace("[9, 9]", "9,")],
        ["## Element `chip`\n\n" + block("json", "[1]")],
        ["## View\n\n" + block("json", '{"content": []}')],
        ["## Processes\n\n" + block("json", CODE)],
        ["## Processes\n\n" + block("js", "a\n```\n\n## Secrets\n\n```js\nb")],
        ["## Processes\n\n" + block("js", f"// {long}")],
        ["## Processes\n\n" + block("js", "// a\u202eb")],
        ["## View\n\n" + block("json", '{"title": "a", "do": "x\\u200b"}')],
        [PROCESSES, "## Abilities\n\n\n"],
        [PROCESSES, "## Abilities\n\n- `../x`\n\n"],
        [PROCESSES, "## Workflow\n\n" + block("js", "x")],
    ):
        files = run(in_parts(*sections))
        assert files == {}, (sections, files)


def check_from_evolos() -> None:
    """What the sharing cell writes for a whole view can be read and drawn."""
    script = cargo_example("evolos-sharing", "issue")
    example = ROOT / "sdk" / "parts" / "examples" / "solitaire.txt"
    issue = json.loads(subprocess.run([*script, str(example)], cwd=ROOT, stdout=subprocess.PIPE, check=True).stdout)
    files = run(issue["body"])
    name = "klondike-solitaire"
    assert len(files) >= 4 and all(path.startswith(f"views/{name}/") for path in files), list(files)
    look = [*cargo_example("evolos-catalog", "look"), str(WORK), str(WORK / "shared" / "views" / name)]
    answer = subprocess.run(look, cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
    assert answer.stdout.strip() == f"{name}: fine", answer.stdout


PROGRAM = ROOT / "services" / "workshop" / "src" / "example.js"


def driver_from_evolos(*words: str) -> str:
    program = PROGRAM.with_name("pci.js") if "pci" in words else PROGRAM
    script = [*cargo_example("evolos-sharing", "driver"), str(program), *words]
    issue = json.loads(subprocess.run(script, cwd=ROOT, stdout=subprocess.PIPE, check=True).stdout)
    assert issue["title"] == "Driver: Receipt Printer (04b8:0202)"
    return issue["body"]


def check_drivers() -> None:
    """What the sharing cell writes for a driver becomes its folder, and EvolOS can run it."""
    check = cargo_example("evolos-driver", "check")
    text = driver_from_evolos()
    folder = "usb/receipt-printer"
    files = run(text.replace("\n", "\r\n"))
    names = ["REPORT.md", "SOURCES.md", "driver.toml", "program.js"]
    assert sorted(files) == [f"{folder}/{name}" for name in names], list(files)
    assert files[f"{folder}/program.js"].decode() == PROGRAM.read_text(encoding="utf-8")
    assert tomllib.loads(files[f"{folder}/driver.toml"].decode()) == {
        "name": "receipt-printer",
        "memory_mib": 16,
        "rights": ["device"],
        "provides": [],
        "match": [{"bus": "usb", "vendor": "04b8", "device": "0202", "status": "tested"}],
    }
    answer = subprocess.run([*check, str(WORK / "shared" / folder)], cwd=ROOT, stdout=subprocess.PIPE, text=True)
    assert (answer.returncode, answer.stdout.strip()) == (0, "receipt-printer: fine"), answer.stdout

    untested = run(driver_from_evolos("untested"))
    assert b'status = "untested"' in untested[f"{folder}/driver.toml"]
    assert RESULTS["untested"].encode() in untested[f"{folder}/REPORT.md"]

    alone = run(driver_from_evolos("alone"))
    assert b"from what it knows, without documents.\n\n## How" in alone[f"{folder}/SOURCES.md"]

    folder = "pci/receipt-printer"
    files = run(driver_from_evolos("pci"))
    assert sorted(files) == [f"{folder}/{name}" for name in names], list(files)
    manifest = tomllib.loads(files[f"{folder}/driver.toml"].decode())
    assert manifest["rights"] == ["device", "device-memory"] and manifest["match"][0]["bus"] == "pci"
    answer = subprocess.run([*check, str(WORK / "shared" / folder)], cwd=ROOT, stdout=subprocess.PIPE, text=True)
    assert (answer.returncode, answer.stdout.strip()) == (0, "receipt-printer: fine"), answer.stdout

    renamed = run(text.replace('"receipt-printer"', '"nvme"'))
    assert b'name = "nvme-107"\n' in renamed["usb/nvme-107/driver.toml"]
    assert "usb/com1-107/program.js" in run(text.replace('"receipt-printer"', '"com1"'))
    assert {"nvme", "ps2", "storage", "driver"} <= taken_by_drivers()
    assert driver_name("a" * 32, 107, {"a" * 32}) == "a" * 28 + "-107"
    assert driver_name("a-", 107, {"a", "a-107"}) == "a-107x"

    for wrong in ('files.read("a")', "x(\n::error::y"):
        [path, *_] = run(text.replace("time.wait(500)", wrong))
        entry = (WORK / "shared" / path).parent
        answer = subprocess.run([*check, str(entry)], cwd=ROOT, stdout=subprocess.PIPE, text=True)
        assert answer.returncode == 2, "the workflow refuses it because of this"
        assert len(answer.stdout.splitlines()) == 1, answer.stdout


def check_refused_drivers() -> None:
    good = driver_from_evolos()
    start, end = good.index("## `SOURCES.md`"), good.index("## `REPORT.md`")
    documents = good.index("- [`sys/dev"), good.index("\n## How the device works")
    works = good.index("Bit 5 of"), good.index("## `REPORT.md`")
    changed = [
        good[:start] + good[end:],
        good[: documents[0]] + good[documents[1] :],
        good[: works[0]] + "````\n\n" + good[works[1] :],
        good[: documents[0]] + "- a\n" * 5000 + "````\n\n" + good[works[1] :],
        good.replace("\n- [`sys/dev/usb/usb.h`]", "\nHello\n- [`sys/dev/usb/usb.h`]"),
        good.replace("const FROM_INTERFACE", "x" * LONGEST_PROGRAM),
        good.replace("Bit 5 of", "x" * LONGEST_SOURCES),
        good.replace(CONSENT, ""),
        good.replace(CONSENT, f"## `build.rs`\n\n````js\nx\n````\n\n{CONSENT}"),
        good.replace(DRIVER, "<!-- evolos:driver:2 -->"),
        good.replace(DRIVER, IN_PARTS),
        good + "And more",
    ]
    for old, *new in (
        ('"receipt-printer"', '"../x"', '"a/b"', '"A"', '""', '"-a"', '"a b"', '"' + "a" * 33 + '"', '"a"\nx = "b"'),
        ("`program.js`", "`../program.js`", "`program.rs`", "`Program.js`"),
        ('["device"]', '["device", "files"]', '["device", "device-memory"]', "[]"),
        ("provides = []", 'provides = ["disk"]'),
        ("memory_mib = 16", "memory_mib = 4096"),
        ('bus = "usb"', 'bus = "pci"'),
        ('vendor = "04b8"', 'vendor = "04B8"', 'vendor = "04b9"', 'vendor = "*"'),
        ('status = "tested"', 'status = "untested"', 'status = "fine"'),
        (RESULTS["tested"], RESULTS["untested"], "It works.", f"{RESULTS['tested']}\n- **PC:** `x`"),
        ("`Receipt Printer`", "``", f"`{'x' * 65}`"),
        ("// Printers", "// \u202ePrinters", "// \x07Printers", "// \ue000Printers"),
        ("Bit 5", "Bit\u200b 5", "````\n\n## `x`\n\n````md\nBit 5"),
    ):
        assert good.count(old) == 1, old
        changed += [good.replace(old, one) for one in new]
    for text in changed:
        assert run(text) == {}, text[:3000]


def cargo_example(package: str, name: str) -> list[str]:
    command = [find_cargo(), "run", "--quiet", "--locked", "--package", package, "--example", name]
    return [*command, "--target", host_target(), "--"]


def first_file(text: str) -> Path:
    [path] = run(text)
    return WORK / "shared" / path


def check_drawing() -> None:
    """EvolOS takes what comes out, also from the largest entry there is."""
    look = [*cargo_example("evolos-catalog", "look"), str(WORK)]
    largest = max((CATALOG / "views").glob("*.json"), key=lambda file: file.stat().st_size)
    # GitHub Actions obeys lines that begin like this.
    order = {**view(), "content": [{"x\n::error::y\r::error::y": 1}]}
    file = first_file(body(json.dumps(order)))
    answer = subprocess.run([*look, str(file)], cwd=ROOT, stdout=subprocess.PIPE, text=True)
    assert answer.returncode == 2, "the workflow refuses it because of this"
    assert len(answer.stdout.splitlines()) == 1 and "error" in answer.stdout, answer.stdout
    for shared in (view(), json.loads(largest.read_text(encoding="utf-8"))["view"]):
        file = first_file(body(json.dumps(shared, indent=2)))
        answer = subprocess.run([*look, str(file)], cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
        assert answer.stdout.strip() == f"{file.stem}: fine", answer.stdout


def main() -> None:
    check_same_text()
    check_names()
    check_refusals()
    check_parts()
    check_refused_parts()
    check_from_evolos()
    check_drawing()
    check_drivers()
    check_refused_drivers()
    shutil.rmtree(WORK)
    print("OK: only what looks like a view or a driver from EvolOS becomes files.")


if __name__ == "__main__":
    main()
