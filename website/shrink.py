"""Leaves out the rules of a style sheet that no page of the website uses."""

import re
from collections.abc import Iterable, Iterator
from html.parser import HTMLParser


class Used(HTMLParser):
    """The elements, classes and attributes in a number of pages."""

    def __init__(self, pages: Iterable[str]) -> None:
        super().__init__()
        self.tags: set[str] = set()
        self.classes: set[str] = set()
        self.attributes: set[str] = set()
        for page in pages:
            self.feed(page)

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        self.tags.add(tag)
        for name, value in attrs:
            self.attributes.add(name)
            if name == "class":
                self.classes.update((value or "").split())

    def fits(self, selector: str) -> bool:
        """Whether an element on some page could match. In doubt, it could."""
        while "(" in selector:
            shorter = re.sub(r"\([^()]*\)", "", selector)
            if shorter == selector:
                return True
            selector = shorter
        attributes = re.findall(r"\[([\w-]+)", selector)
        selector = re.sub(r"\[[^\]]*\]", "", selector)
        return (
            self.attributes.issuperset(attributes)
            and self.classes.issuperset(re.findall(r"\.([\w-]+)", selector))
            and self.tags.issuperset(re.findall(r"(?:^|[\s>+~])([a-z][a-z0-9]*)", selector))
        )


def rules(style: str) -> Iterator[tuple[str, str]]:
    """Each rule as the part before the braces and the part inside them."""
    start = depth = inside = 0
    for found in re.finditer(r"\"(?:\\.|[^\"\\])*\"|'(?:\\.|[^'\\])*'|url\([^\"')]*\)|[{};]", style):
        sign = found[0]
        if sign == "{":
            depth += 1
            if depth == 1:
                inside = found.end()
        elif sign == "}":
            depth -= 1
            if depth == 0:
                yield style[start:inside - 1].strip(), style[inside:found.start()]
                start = found.end()
        elif sign == ";" and depth == 0:
            start = found.end()


def shrink(style: str, used: Used) -> str:
    """The style sheet without what `used` does not need. The note on its license stays."""
    note = re.match(r"\s*(?:@charset[^;]*;)?\s*(/\*!.*?\*/)", style, re.S)
    plain = re.sub(r"/\*.*?\*/", "", style, flags=re.S)
    return (note[1] + "\n" if note else "") + needed(plain, used)


def needed(style: str, used: Used) -> str:
    kept, moves = "", []
    for before, inside in rules(style):
        if before.startswith(("@media", "@supports")):
            inside = needed(inside, used)
            kept += f"{before}{{{inside}}}" if inside else ""
        elif before.startswith("@keyframes"):
            moves.append((before, inside))
        elif before.startswith("@"):
            kept += f"{before}{{{inside}}}"
        else:
            selectors = [one for one in re.split(r",(?![^(]*\))", before) if used.fits(one.strip())]
            kept += f"{','.join(selectors)}{{{inside}}}" if selectors else ""
    return kept + "".join(f"{before}{{{inside}}}" for before, inside in moves if re.search(rf"animation[^;}}]*[\s:,]{re.escape(before.split()[1])}(?![\w-])", kept))
