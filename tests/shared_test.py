"""Gives issues to `tools/shared.py`, as EvolOS and as strangers write them, and
lets EvolOS draw what comes out."""

import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

from build import find_cargo, host_target  # noqa: E402
from shared import CATALOG, CONSENT, LONGEST_ENTRY, MARKER, name_for  # noqa: E402

WORK = ROOT / "target" / "shared-test"
NAME = re.compile("[a-z-]{1,32}")


def view(title: object = "Counts sheep", text: str = "x") -> dict:
    return {"title": title, "values": {"count": 1}, "content": [{"counter": "count"}, {"text": text}]}


def body(content: str) -> str:
    start = f"{MARKER}\n\nBuilt with EvolOS and shared by the person who signed in.\n\n"
    return f"{start}```json\n{content}\n```\n\n{CONSENT}\n"


def check_same_text() -> None:
    """EvolOS writes the text around a view in Rust, and `shared.py` reads it."""
    source = ROOT / "services" / "sharing" / "src" / "contribution.rs"
    written = re.sub(r"\\\n\s*", "", source.read_text(encoding="utf-8"))
    begin, end = body("|").split("|")
    assert f'"{begin}"' in written and f'"{end.rstrip()}"' in written


def run(text: str | None, number: int = 107) -> Path | None:
    """The file that an issue becomes."""
    folder = WORK / "shared"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    event = WORK / "event.json"
    event.write_text(json.dumps({"issue": {"number": number, "body": text}}), encoding="utf-8")
    script = [sys.executable, str(ROOT / "tools" / "shared.py"), str(folder)]
    subprocess.run(script, env={**os.environ, "GITHUB_EVENT_PATH": str(event)}, stdout=subprocess.DEVNULL, check=True)
    files = list(folder.iterdir())
    assert len(files) <= 1
    return files[0] if files else None


def entry(shared: dict, name: str) -> dict:
    file = run(body(json.dumps(shared)))
    assert file and file.stem == name and NAME.fullmatch(name), file
    data = file.read_bytes()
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
    entry(view("羊 1 2 3"), "view-bah")
    entry(view("🐑"), "view-bah")
    entry(view("sheep " * 100), "sheep-sheep-sheep-sheep-sheep-sh")
    entry(view("ä" * 300), "a" * 32)
    entry(view("../../.github/workflows/x"), "github-workflows-x")
    assert entry(view("safe‮\x07 title"), "safe-title")["about"] == "safe title"
    # The longest that EvolOS sends, see `LONGEST` in sdk/views/src/share.rs.
    long = view(" ".join(f"{chr(97 + part % 26) * 38}ä" for part in range(50)))
    rest = (30 << 10) - len(json.dumps(long, ensure_ascii=False, separators=(",", ":")).encode())
    long["content"][1]["text"] = "x" * (rest + 1)
    entry(long, "a" * 32)

    assert name_for("Tip", 107, {"tip", "tip-bah"}) == "tip-bahx"


def check_refusals() -> None:
    good = json.dumps(view())
    assert run(body(good).replace("\n", "\r\n"))
    for text in (
        None,
        "",
        "Something else",
        body(good).replace(CONSENT, ""),
        body(good).replace(MARKER, "<!-- evolos:view:2 -->"),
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
    ):
        assert run(text) is None, text and text[:200]


def check_drawing() -> None:
    """EvolOS takes what comes out, also from the largest entry there is."""
    look = [find_cargo(), "run", "--quiet", "--locked", "--package", "evolos-catalog", "--example", "look"]
    look += ["--target", host_target(), "--", str(WORK)]
    largest = max(CATALOG.glob("*.json"), key=lambda file: file.stat().st_size)
    # GitHub Actions obeys lines that begin like this.
    order = {**view(), "content": [{"x\n::error::y\r::error::y": 1}]}
    file = run(body(json.dumps(order)))
    answer = subprocess.run([*look, str(file)], cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
    assert len(answer.stdout.splitlines()) == 1 and "error" in answer.stdout, answer.stdout
    for shared in (view(), json.loads(largest.read_text(encoding="utf-8"))["view"]):
        file = run(body(json.dumps(shared, indent=2)))
        answer = subprocess.run([*look, str(file)], cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
        assert answer.stdout.strip() == f"{file.stem}: fine", answer.stdout


def main() -> None:
    check_same_text()
    check_names()
    check_refusals()
    check_drawing()
    shutil.rmtree(WORK)
    print("OK: only what looks like a view from EvolOS becomes an entry of the catalog.")


if __name__ == "__main__":
    main()
