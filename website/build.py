"""Builds the website from this repository and the wiki, and checks every link inside it."""

import argparse
import datetime
import functools
import html
import http.server
import json
import re
import shutil
import struct
import subprocess
import sys
import tomllib
from html.parser import HTMLParser
from pathlib import Path, PurePosixPath
from urllib.parse import unquote, urlsplit

from markdown_it import MarkdownIt

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path[:0] = [str(HERE), str(ROOT / "tools")]

from pictures import versions  # noqa: E402
from shrink import Used, shrink  # noqa: E402
from upcycling import EVIDENCE, STATES, WAYS  # noqa: E402

TARGET = ROOT / "target" / "website"
SITE = "https://evolos.org"
CODE = "https://github.com/Rothy/EvolOS"
# Not a secret: search engines read it on the website, to know that a notice is from us.
INDEX_KEY = "520585039276d56e47a0d3b5a5325fb8"
WIKI = f"{CODE}/wiki"
MENU = ("computers", "embedded", "upcycling", "features", "security", "docs")
# These open a list of the pages below them.
LISTS = ("features",)
FONTS = ("AtkinsonHyperlegibleNext-Regular.ttf", "AtkinsonHyperlegibleNext-Bold.ttf", "AtkinsonHyperlegibleMono-Regular.ttf")
SUMMARY = "A free operating system with its own Rust microkernel. An open AI model runs on your PC, without a cloud. Starts from a USB stick, also on older PCs."
TOPICS = "sdk/handbook/topics"
SAFETY = "Never open a device with mains voltage inside."


def slug(text: str) -> str:
    """The anchor that GitHub gives a heading."""
    return re.sub(r"[^\w\- ]", "", text.strip().lower()).replace(" ", "-")


def size(file: Path) -> tuple[int, int]:
    """Width and height of a PNG, so that nothing jumps while it loads."""
    head = file.read_bytes()[:24]
    if head[:8] != b"\x89PNG\r\n\x1a\n":
        sys.exit(f"{file.name} is not a PNG")
    return struct.unpack(">II", head[16:24])


def git(folder: Path, *command: str) -> str:
    return subprocess.run(["git", "-C", str(folder), "-c", "core.quotePath=off", *command], capture_output=True, encoding="utf-8").stdout


@functools.cache
def history(folder: Path) -> dict[str, str]:
    """The day of the last change of each file. Empty if git does not know it, as in a copy with only the last commit."""
    if git(folder, "rev-parse", "--is-shallow-repository").strip() != "false":
        return {}
    days: dict[str, str] = {}
    day = ""
    for line in git(folder, "log", "--format=@%cs", "--name-only").splitlines():
        if line.startswith("@"):
            day = line[1:]
        elif line:
            days[line] = max(day, days.get(line, ""))
    return days


def changed(folder: Path, *places: str) -> str:
    """The day of the last change of files or folders, such as 2026-12-30, or nothing if it is not known."""
    return max((day for file, day in history(folder).items() if any(file == place or file.startswith(f"{place}/") for place in places)), default="")


def part(text: str, heading: str) -> str:
    """One part of a file, with its heading as the title."""
    found = re.search(rf"^## {re.escape(heading)}\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not found:
        sys.exit(f"There is no heading {heading!r} any more")
    return f"# {heading}\n{found[1]}"


class Site:
    def __init__(self, wiki: Path, out: Path, live: bool) -> None:
        self.wiki, self.out, self.live = wiki, out, live
        self.copied: dict[str, Path] = {}
        self.pages = tomllib.loads((HERE / "pages.toml").read_text(encoding="utf-8"))["page"]
        self.devices = [
            (file.parent, tomllib.loads(file.read_text(encoding="utf-8")))
            for file in sorted((ROOT / "upcycling").glob("*/**/device.toml"))
        ]
        self.by_source = {page["source"]: page for page in self.pages if "source" in page and "part" not in page}
        self.by_wiki = {page["wiki"]: page for page in self.pages if "wiki" in page}
        self.addresses: list[tuple[str, str]] = []
        self.markdown = MarkdownIt("commonmark", {"html": True}).enable("table")
        for kind in ("html_block", "html_inline"):
            self.markdown.add_render_rule(kind, lambda _self, tokens, index, *_: safe(tokens[index].content))

    # Links and pictures

    def device_address(self, folder: Path) -> str:
        return folder.relative_to(ROOT).as_posix()

    def in_repository(self, path: str, anchor: str) -> str:
        """The page for a file of the repository, or the file at GitHub."""
        path = path.strip("/")
        if not path or path == "README.md":
            return "/status/" if anchor == "what-works-today" else CODE + (f"#{anchor}" if anchor else "")
        end = f"#{anchor}" if anchor else ""
        page = self.by_source.get(path) or self.by_source.get(f"{path}/README.md")
        if page:
            return f"/{page['address']}/{end}"
        if path in ("upcycling", "upcycling/README.md"):
            return "/upcycling/"
        folder = ROOT / path.removesuffix("/README.md")
        if any(folder == device for device, _ in self.devices):
            return f"/{self.device_address(folder)}/{end}"
        if not (ROOT / path).exists():
            sys.exit(f"A link leads to {path}, which does not exist")
        return f"{CODE}/{'tree' if (ROOT / path).is_dir() else 'blob'}/main/{path}{end}"

    def link(self, href: str, base: PurePosixPath | None) -> str:
        """Where a link leads on the website. `base` is the folder of the file, or None in the wiki."""
        if href.startswith(("#", "/", "mailto:")):
            return href
        address, _, anchor = href.partition("#")
        if address.startswith(f"{WIKI}/") or address == WIKI:
            name = address.removeprefix(WIKI).strip("/")
            return f"/{self.by_wiki[name]['address']}/" if name in self.by_wiki else ("/" if not name else href)
        for start in (f"{CODE}/blob/main/", f"{CODE}/tree/main/"):
            if address.startswith(start):
                return self.in_repository(unquote(address.removeprefix(start)), anchor)
        if address == CODE and anchor:
            return self.in_repository("", anchor)
        if urlsplit(href).scheme:
            return href
        if base is None:
            page = self.by_wiki.get(address)
            return f"/{page['address']}/" if page else f"{WIKI}/{href}"
        parts: list[str] = []
        for piece in (base / unquote(address)).parts:
            parts = parts[:-1] if piece == ".." else [*parts, piece]
        return self.in_repository("/".join(parts), anchor)

    def picture(self, source: str, base: PurePosixPath | None) -> tuple[str, Path]:
        """Copies a picture to the website. Returns its address and the file it came from."""
        if source.startswith("wiki:"):
            source, base = f"images/{source.removeprefix('wiki:')}", None
        if urlsplit(source).scheme:
            sys.exit(f"The website shows only its own pictures, not {source}")
        file = self.wiki / source if base is None else ROOT / base / source
        place = f"/images/{file.name}"
        (self.out / "images").mkdir(parents=True, exist_ok=True)
        copy = self.out / place[1:]
        if self.copied.setdefault(place, file) != file and self.copied[place].read_bytes() != file.read_bytes():
            sys.exit(f"Two different pictures have the name {file.name}: {self.copied[place]} and {file}")
        shutil.copyfile(file, copy)
        return place, file

    def image(self, source: str, base: PurePosixPath | None, text: str, first: bool) -> str:
        """The element for a picture. The browser takes the smallest version that is sharp enough."""
        place, file = self.picture(source, base)
        width, height = size(file)
        choice = []
        for wide, version in versions(file).items():
            name = f"{file.stem}-{wide}.webp"
            shutil.copyfile(version, self.out / "images" / name)
            choice.append(f"/images/{name} {wide}w")
        # Some pictures lie between two widths of the service. The original is the sharp one then.
        if choice and width > max(versions(file)):
            choice.append(f"{place} {width}w")
        # The text is 1056 pixels wide, or as wide as the screen without its margins.
        smaller = f' srcset="{", ".join(choice)}" sizes="min({width}px, 1056px, 100vw - 24px)"' if choice else ""
        when = ' fetchpriority="high"' if first else ' loading="lazy"'
        return f'<img src="{place}"{smaller} alt="{html.escape(text)}" width="{width}" height="{height}"{when}>'

    # Text

    def body(self, text: str, base: PurePosixPath | None, top: bool = True) -> str:
        """HTML of a text. It has one title, headings with anchors, and links that lead to the website.

        `top` says that the text is at the top of the page, so its first picture loads at once."""
        if base is None:
            text = re.sub(r"\[\[([^\]]+)\]\]", lambda found: f"[{found[1]}]({WIKI}/{found[1].replace(' ', '-')})", text)
        tokens = self.markdown.parse(text)
        titles, used, pictures = 0, {}, 0
        for index, token in enumerate(tokens):
            if token.type == "heading_open":
                if token.tag == "h1":
                    titles += 1
                    if titles > 1:
                        token.tag = tokens[index + 2].tag = "h2"
                name = slug("".join(child.content for child in tokens[index + 1].children or []))
                count = used.get(name, 0)
                used[name] = count + 1
                token.attrSet("id", f"{name}-{count}" if count else name)
            for child in token.children or []:
                if child.type == "link_open":
                    child.attrSet("href", self.link(str(child.attrGet("href")), base))
                elif child.type == "image":
                    pictures += 1
                    child.type, child.content = "html_picture", self.image(str(child.attrGet("src")), base, child.content, top and pictures == 1)
        self.markdown.renderer.rules["html_picture"] = lambda tokens, index, *_: tokens[index].content
        result = self.markdown.renderer.render(tokens, self.markdown.options, {})
        return result.replace("<table>", '<div class="table-responsive"><table class="table">').replace("</table>", "</table></div>")

    def device_list(self) -> str:
        rows = "".join(
            f'<li><a href="/{self.device_address(folder)}/">{html.escape(device["name"])}</a> {state(device)}'
            f'<p>Next: {html.escape(device["next"])}</p></li>'
            for folder, device in self.devices
        )
        return f'<ul class="devices">{rows}</ul>'

    def model_list(self) -> str:
        models = json.loads((ROOT / "services/library/models.json").read_text(encoding="utf-8"))["models"]
        rows = "".join(
            f"<tr><td>{html.escape(model['name'])}</td><td>{model['memory_mib'] / 1024:.1f} GB</td><td>{html.escape(model['about'])}</td></tr>"
            for model in models
        )
        return f'<div class="table-responsive"><table class="table"><thead><tr><th>Model</th><th>Memory of the PC</th><th>What to expect</th></tr></thead><tbody>{rows}</tbody></table></div>'

    def topics(self, names: list[str], level: str) -> str:
        """Topics of the handbook, without their search words."""
        texts = [(ROOT / TOPICS / f"{name}.md").read_text(encoding="utf-8") for name in names]
        joined = "\n\n".join(re.sub(r"^>.*\n?", "", text, flags=re.M).replace("# ", f"{level} ", 1) for text in texts)
        return self.body(joined, PurePosixPath(TOPICS), top=False)

    # Pages

    def article(self, content: str, day: str = "") -> str:
        if day:
            date = datetime.date.fromisoformat(day)
            content += f'<p class="changed">Last changed on <time datetime="{day}">{date.day} {date:%B} {date.year}</time></p>'
        return f'<article class="container">{content}</article>'

    def day_of(self, page: dict) -> str:
        """When the texts of a page changed for the last time."""
        days = [changed(ROOT, *(f"{TOPICS}/{name}.md" for name in page["answers"]))] if "answers" in page else []
        if "wiki" in page:
            days.append(changed(self.wiki, f"{page['wiki']}.md"))
        elif page.get("handbook"):
            days.append(changed(ROOT, TOPICS))
        elif "part" in page:
            lines = f"-L/^## {re.escape(page['part'])}/,/^## /:{page['source']}"
            days.append(git(ROOT, "log", "-1", "-s", "--format=%cs", lines).strip() if history(ROOT) else "")
        elif "source" in page:
            days.append(changed(ROOT, page["source"]))
        # Without the day of one text, the day of the page is not known.
        return max(days) if days and all(days) else ""

    def write(self, address: str, title: str, description: str, content: str, trail: list[tuple[str, str]], kind: str, picture: str = "chat.png", day: str = "") -> None:
        where = f"{SITE}/{address}/" if address and address != "404" else f"{SITE}/"
        crumbs = ""
        maker = {
            "@type": "Organization", "@id": f"{SITE}/#organization", "name": "EvolOS", "url": f"{SITE}/",
            "logo": f"{SITE}/icon.svg", "email": "hello@evolos.org", "sameAs": [CODE],
        }
        about: list[dict[str, object]] = [maker]
        dated = {"dateModified": day} if day else {}
        by = {"publisher": {"@id": maker["@id"]}}
        if not address:
            about.append({
                "@type": "SoftwareApplication", "name": "EvolOS", "url": where, "applicationCategory": "OperatingSystem",
                "description": description, "isAccessibleForFree": True, "license": "https://www.gnu.org/licenses/gpl-3.0.html",
                "sameAs": [CODE], **by, **dated,
            })
        if trail:
            links = "".join(f'<li class="breadcrumb-item"><a href="{place}">{html.escape(name)}</a></li>' for name, place in trail[:-1])
            last = f'<li class="breadcrumb-item active" aria-current="page">{html.escape(trail[-1][0])}</li>'
            crumbs = f'<nav class="container" aria-label="Breadcrumb"><ol class="breadcrumb">{links}{last}</ol></nav>'
            about.append({"@type": "WebPage", "name": title, "url": where, "description": description, "inLanguage": "en", **by, **dated})
            about.append({
                "@type": "BreadcrumbList",
                "itemListElement": [
                    {"@type": "ListItem", "position": place, "name": name, "item": SITE + link}
                    for place, (name, link) in enumerate(trail, 1)
                ],
            })
        names = {page["address"]: page["name"] for page in self.pages}
        here = f"/{address}/"

        def entry(name: str) -> str:
            return f'<li><a href="/{name}/"{" aria-current=page" if here.startswith(f"/{name}/") else ""}>{names[name]}</a></li>'

        def below(name: str) -> str:
            mark = ' class="here"' if here.startswith(f"/{name}/") else ""
            items = "".join(entry(other) for other in names if other.startswith(f"{name}/"))
            return f"<li><details><summary{mark}>{names[name]}</summary><ul>{items}</ul></details></li>"

        menu = "".join(below(name) if name in LISTS else entry(name) for name in MENU)
        foot = "".join(f'<li><a href="/{name}/">{names[name]}</a></li>' for name in names if not name.startswith("docs/"))
        imprint = '<li><a href="/imprint/">Imprint</a></li>' if (HERE / "imprint.md").exists() else ""
        hidden = "" if self.live else '<meta name="robots" content="noindex">'
        values = {
            "title": html.escape(title), "description": html.escape(description), "where": where,
            "first": hidden if address == "404" else f'{hidden}<link rel="canonical" href="{where}">',
            "about": json.dumps({"@context": "https://schema.org", "@graph": about}, ensure_ascii=False).replace("<", "\\u003c"), "menu": menu, "crumbs": crumbs, "content": content,
            "foot": foot, "imprint": imprint, "kind": kind, "code": CODE, "picture": f"{SITE}/images/{picture}",
        }
        text = re.sub(r"\{\{(\w+)\}\}", lambda found: values[found[1]], (HERE / "page.html").read_text(encoding="utf-8"))
        file = self.out / address / "index.html" if address != "404" else self.out / "404.html"
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8", newline="\n")
        if address != "404":
            self.addresses.append((where, day))

    def home(self) -> None:
        """The home page is a talk: each heading is a question, the text below it the answer."""
        intro, *talk = re.split(r"^## ", (HERE / "home.md").read_text(encoding="utf-8"), flags=re.M)
        chat = self.image("wiki:chat.png", None, "A chat in EvolOS. The panel on the right shows the cells and how they are connected", True)
        content = (
            f'<header class="hero"><div class="container">{self.body(intro, PurePosixPath("."))}'
            '<p class="actions"><a class="btn btn-primary" href="/docs/usb-stick/">Start it from a USB stick</a>'
            f'<a class="btn btn-outline-light" href="{CODE}">Code at GitHub</a></p>'
            f'<figure>{chat}'
            "<figcaption>Real screenshot, taken in QEMU. Every part of EvolOS runs in a cell of its own, also the AI.</figcaption></figure></div></header>"
            '<div class="container talk">'
        )
        for turn in talk:
            question, _, answer = turn.partition("\n")
            reply = self.body(answer, PurePosixPath("."), top=False).replace("<p>{{devices}}</p>", self.device_list())
            content += f'<section><h2 id="{slug(question)}"><span>{html.escape(question)}</span></h2><div class="answer">{reply}</div></section>'
        content += '<p class="origin">The code of EvolOS drew these pictures with example data. The page of the board is a screenshot from QEMU with a real board.</p></div>'
        self.write("", "EvolOS: the AI-centric operating system for the PC you have", SUMMARY, content, [], "home", day=changed(ROOT, "website/home.md"))

    def text_of(self, page: dict) -> str:
        if "wiki" in page:
            return self.body((self.wiki / f"{page['wiki']}.md").read_text(encoding="utf-8"), None)
        if page.get("handbook"):
            names = sorted(file.stem for file in (ROOT / TOPICS).glob("*.md"))
            return "<h1>Questions and answers</h1><p>The AI in EvolOS answers from these texts. “This PC” is the one that runs EvolOS.</p>" + self.topics(names, "##")
        if page.get("index"):
            items = "".join(
                f'<li><a href="/{other["address"]}/">{other["name"]}</a><p>{html.escape(other["description"])}</p></li>'
                for other in self.pages if other["address"].startswith(f"{page['address']}/")
            )
            note = self.body(page["note"], PurePosixPath(".")) if "note" in page else ""
            return f'<h1>{page["name"]}</h1><ul class="devices">{items}</ul>{note}'
        text = (ROOT / page["source"]).read_text(encoding="utf-8")
        if "part" in page:
            text = part(text, page["part"])
        return self.body(text, PurePosixPath(page["source"]).parent)

    def build(self) -> None:
        shutil.rmtree(self.out, ignore_errors=True)
        self.home()
        names = {page["address"]: page["name"] for page in self.pages}
        for page in self.pages:
            content = self.text_of(page).replace("<p>{{models}}</p>", self.model_list())
            if page.get("devices"):
                content = content.replace("</h1>", '</h1><p><a href="#devices">See the devices</a></p>', 1)
                content += f'<h2 id="devices">Devices</h2><p><strong>{SAFETY}</strong> Each page says what a person has really tried.</p>{self.device_list()}<p><a href="{CODE}/tree/main/upcycling#add-a-device">Add a device</a></p>'
            if "headline" in page:
                # The title of the wiki makes room for one that names the subject.
                titles = f'<h1>{html.escape(page["headline"])}</h1>', f'<h2 id="{slug(page["section"])}">{html.escape(page["section"])}</h2>'
                content = re.sub(r"<h1[^>]*>.*?</h1>", lambda _: "".join(titles), content, count=1, flags=re.S)
            if "lead" in page:
                content = content.replace("</h1>", f'</h1><p class="lead">{html.escape(page["lead"])}</p>', 1)
            if "answers" in page:
                content += (
                    '<h2 id="questions">Questions and answers</h2><p>The AI in EvolOS answers from these texts too. “This PC” is the one that runs EvolOS. '
                    f'<a href="/answers/">All questions and answers</a></p>{self.topics(page["answers"], "###")}'
                )
            day = self.day_of(page)
            trail = [("EvolOS", "/")]
            above, _, _ = page["address"].rpartition("/")
            if above:
                trail.append((names[above], f"/{above}/"))
            trail.append((page["name"], f"/{page['address']}/"))
            picture = page.get("picture", "chat.png")
            if picture != "chat.png":
                self.picture(f"wiki:{picture}", None)
            self.write(page["address"], page["title"], page["description"], self.article(content, day), trail, "reading", picture, day)
        for folder, device in self.devices:
            self.device(folder, device)
        if (HERE / "imprint.md").exists():
            text = self.body((HERE / "imprint.md").read_text(encoding="utf-8"), PurePosixPath("website"))
            self.write("imprint", "Imprint", "Who is responsible for this website.", f'<article class="container">{text}</article>', [("EvolOS", "/"), ("Imprint", "/imprint/")], "reading")
        missing = '<article class="container"><h1>This page does not exist</h1><p>Go to the <a href="/">start</a>, to the <a href="/docs/">documentation</a> or to the <a href="/upcycling/#devices">devices</a>.</p></article>'
        self.write("404", "This page does not exist", "This page does not exist.", missing, [], "reading")
        self.files()

    def device(self, folder: Path, device: dict) -> None:
        address, name = self.device_address(folder), device["name"]
        base = PurePosixPath(address)
        text = self.body((folder / "README.md").read_text(encoding="utf-8"), base)
        rows = "".join(
            f"<tr><td>{html.escape(piece['what'])}</td><td>{html.escape(piece['name'])}</td><td>{piece['evidence'].capitalize()}</td></tr>"
            for piece in device["part"] if piece["evidence"] in EVIDENCE
        )
        voltage = f"<dt>Voltage from outside</dt><dd>{device['voltage']} V</dd>" if "voltage" in device else ""
        facts = (
            f'<dl class="facts"><dt>State</dt><dd>{state(device)}</dd><dt>Way</dt><dd>{WAYS[device["way"]]}</dd>{voltage}</dl>'
            f'<p class="safety">{SAFETY} Unplug every device before you open it.</p>'
        )
        text = text.replace("</h1>", f"</h1>{facts}", 1)
        more = "".join(
            f'<li><a href="{CODE}/blob/main/{address}/{file}">{label}</a></li>'
            for file, label in (("REPORT.md", "Report of a person who tried it"), ("ANALYSIS.md", "Analysis by an AI, not checked"), ("SOURCES.md", "Where the facts come from"))
            if (folder / file).exists()
        )
        text += (
            '<h2 id="parts">Parts</h2><div class="table-responsive"><table class="table"><thead><tr><th>Part</th><th>Name</th><th>Evidence</th></tr></thead>'
            f"<tbody>{rows}</tbody></table></div><p>Proven means that a person saw it or the manufacturer says so.</p><h2 id=\"more\">More</h2><ul>{more}</ul>"
            f'<p>Do you have this device? <a href="{CODE}/issues/new?template=hardware.yml">Tell us what you tried</a>.</p>'
        )
        day = changed(ROOT, address)
        self.write(
            address, f"{name}: a second life with EvolOS",
            f"{name}: what is inside, what is possible with EvolOS and what somebody has tried. State today: {STATES[device['state']].lower()}.",
            self.article(text, day), [("EvolOS", "/"), ("Upcycling", "/upcycling/"), (name, f"/{address}/")], "reading", "device-usb.png", day,
        )

    def files(self) -> None:
        for font in FONTS:
            (self.out / "fonts").mkdir(exist_ok=True)
            shutil.copyfile(ROOT / "elements/assets" / font, self.out / "fonts" / font)
        used = Used(file.read_text(encoding="utf-8") for file in self.out.rglob("*.html"))
        bootstrap = shrink((ROOT / "vendor/bootstrap/bootstrap.min.css").read_text(encoding="utf-8"), used)
        (self.out / "style.css").write_text(bootstrap + "\n" + (HERE / "style.css").read_text(encoding="utf-8"), encoding="utf-8", newline="\n")
        shutil.copyfile(HERE / "icon.svg", self.out / "icon.svg")
        rule = f"Allow: /\n\nSitemap: {SITE}/sitemap.xml" if self.live else "Disallow: /"
        (self.out / "robots.txt").write_text(f"User-agent: *\n{rule}\n", encoding="utf-8", newline="\n")
        places = "".join(f"<url><loc>{address}</loc>{f'<lastmod>{day}</lastmod>' if day else ''}</url>" for address, day in self.addresses)
        (self.out / "sitemap.xml").write_text(f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{places}</urlset>\n', encoding="utf-8", newline="\n")
        if self.live:
            (self.out / f"{INDEX_KEY}.txt").write_text(INDEX_KEY, encoding="utf-8")
        (self.out / "llms.txt").write_text(self.overview(), encoding="utf-8", newline="\n")

    def overview(self) -> str:
        """A list of all pages for AI models, see llmstxt.org."""
        def entries(pages: list[dict]) -> str:
            return "\n".join(f"- [{page['name']}]({SITE}/{page['address']}/): {page['description']}" for page in pages)

        docs = [page for page in self.pages if page["address"].startswith("docs/")]
        devices = "\n".join(
            f"- [{device['name']}]({SITE}/{self.device_address(folder)}/): {STATES[device['state']]}. Next: {device['next']}" for folder, device in self.devices
        )
        return (
            f"# EvolOS\n\n> {SUMMARY}\n\nEvolOS is an early prototype. [What works today]({SITE}/status/) says for each part where it was tested.\n\n"
            f"## Pages\n\n{entries([page for page in self.pages if page not in docs])}\n\n## Documentation\n\n{entries(docs)}\n- [Code]({CODE}): everything is free under the GPL.\n\n"
            f"## Old devices\n\n{devices}\n"
        )


def state(device: dict) -> str:
    return f'<span class="state state-{device["state"].replace(" ", "-")}">{STATES[device["state"]]}</span>'


def safe(text: str) -> str:
    """Lets only small print and line breaks through, because others can write in the wiki too."""
    text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
    pieces = re.split(r"(</?sub>|<br ?/?>)", text)
    allowed = {"<sub>": "<small>", "</sub>": "</small>"}
    return "".join(allowed.get(piece, "" if piece.startswith("<br") else html.escape(piece, quote=False)) for piece in pieces)


class Links(HTMLParser):
    def __init__(self, text: str) -> None:
        super().__init__()
        self.links: list[str] = []
        self.names: set[str] = set()
        self.titles = 0
        self.feed(text)

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        self.titles += tag == "h1"
        for name, value in attrs:
            if name == "id" and value:
                self.names.add(value)
            elif name in ("href", "src") and value:
                self.links.append(value)


def problems(out: Path) -> list[str]:
    """Links that lead nowhere, and pages without exactly one title."""
    pages = {file: Links(file.read_text(encoding="utf-8")) for file in out.rglob("*.html")}
    found = [f"{file.relative_to(out).as_posix()} has {page.titles} titles" for file, page in pages.items() if page.titles != 1]
    for file, page in pages.items():
        for link in page.links:
            if link.startswith(SITE):
                link = link.removeprefix(SITE) or "/"
            if urlsplit(link).scheme:
                continue
            address, _, anchor = link.partition("#")
            goal = file if not address else out / unquote(address).lstrip("/")
            goal = goal / "index.html" if goal.is_dir() else goal
            if not goal.is_file() or anchor and anchor not in pages[goal].names:
                found.append(f"{file.relative_to(out).as_posix()} links to {link}, which does not exist")
    return found


class Server(http.server.ThreadingHTTPServer):
    request_queue_size = 64


def fetch_wiki() -> Path:
    folder = TARGET / "wiki"
    command = ["git", "-C", str(folder), "pull", "--quiet", "--ff-only"] if folder.exists() else ["git", "clone", "--quiet", f"{CODE}.wiki.git", str(folder)]
    subprocess.run(command, check=True)
    return folder


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wiki", type=Path, help="use this copy of the wiki instead of fetching it")
    parser.add_argument("--live", action="store_true", help="build for evolos.org, where search engines may read it")
    parser.add_argument("--serve", action="store_true", help="show the website at http://localhost:8080 afterwards")
    chosen = parser.parse_args()
    if chosen.live and not (HERE / "imprint.md").exists():
        sys.exit("The website goes live only with an imprint in website/imprint.md")
    site = Site(chosen.wiki or fetch_wiki(), TARGET / "site", chosen.live)
    site.build()
    if found := problems(site.out):
        sys.exit("\n".join(found))
    print(f"OK: {len(site.addresses)} pages in {site.out}", flush=True)
    if chosen.serve:
        handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=site.out)
        print("http://localhost:8080", flush=True)
        Server(("127.0.0.1", 8080), handler).serve_forever()


if __name__ == "__main__":
    main()
