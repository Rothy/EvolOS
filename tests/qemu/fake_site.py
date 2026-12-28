"""Two small web sites. Only a `fetcher` that was built for tests trusts them."""

import re
import ssl
import struct
import zlib

from fake_github import Encrypted, FakeGitHub

# Colors that nothing in EvolOS has.
SKY = b"\x20\x60\xc0"
GRASS = b"\x30\xa0\x40"
BRICK = b"\xb0\x40\x30"
SAND = b"\xe0\xc0\x90"

PAGE = """<!doctype html>
<html lang="en"><head><title>Garden news</title>
<link rel="stylesheet" href="https://www.example.com/style.css"></head>
<body><h1>What grows today</h1>
<p>The tomatoes are ripe.</p>
<img src="/picture.png" alt="A brick wall">
<a class="wide" href="/old">Read about the soil</a>
<a class="wide" href="https://example.org/">Visit the neighbors</a>
<img src="https://example.org/shared.png" alt="A path">
<form action="/find"><input class="wide" name="q"></form></body></html>"""
STYLE = """body { margin: 0; background: #2060c0; color: #fff; font: 20px sans-serif }
h1, p { margin: 0; padding: 20px }
img, .wide { display: block; box-sizing: border-box; border: 0; height: 100px; width: 400px }
.wide { background: #30a040; color: #fff }
"""
SOIL = """<!doctype html><html lang="en"><title>The soil</title>
<body style="margin: 0; background: #e0c090"><h1>The soil</h1>
<p>It is dark and warm.</p></body></html>"""
NEIGHBORS = """<!doctype html><html lang="en"><title>The neighbors</title>
<body style="margin: 0; background: #b04030"><h1>The neighbors</h1></body></html>"""

# Nearly empty until its script runs.
SHOP = """<!doctype html><html lang="en"><title>The shop</title>
<style>body { margin: 0; background: #e0c090 }
p, div, button { display: block; box-sizing: border-box; margin: 0; height: 100px; width: 400px }
</style><p>The shop needs JavaScript.</p><div id="news"></div>
<button id="more">More</button><button id="loop">Count</button><button id="memory">Collect</button>
<script src="/shop.js"></script></html>"""
SHOP_SCRIPT = """const news = document.getElementById("news");
const on = (id, act) => document.getElementById(id).addEventListener("click", act);
document.body.style.background = "#30a040";
fetch("/stock.json").then((it) => it.json()).then((it) => { news.style.background = it.color; });
on("more", () => {
  let left = 3;
  const timer = setInterval(() => {
    if (--left) return;
    clearInterval(timer);
    news.style.background = "#b04030";
  }, 50);
});
on("loop", () => { setTimeout(() => { while (true) {} }, 1); });
on("memory", () => { let all = "all"; while (true) all += all; });
"""


def picture(color: bytes, size: int = 100) -> bytes:
    def part(kind: bytes, content: bytes) -> bytes:
        check = zlib.crc32(kind + content)
        return struct.pack("!I", len(content)) + kind + content + struct.pack("!I", check)

    head = struct.pack("!IIBBBBB", size, size, 8, 2, 0, 0, 0)
    # Not packed, so it needs several messages.
    points = zlib.compress((b"\0" + color * size) * size, 0)
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", head) + part(b"IDAT", points) + part(b"IEND", b"")


FILES = {
    "example.com/": ("text/html; charset=utf-8", PAGE.encode()),
    "www.example.com/style.css": ("text/css", STYLE.encode()),
    "example.com/picture.png": ("image/png", picture(BRICK)),
    "example.com/soil": ("text/html", SOIL.encode()),
    "example.com/find?q=soil": ("text/html", SOIL.encode()),
    "example.com/shop": ("text/html", SHOP.encode()),
    "example.com/shop.js": ("text/javascript", SHOP_SCRIPT.encode()),
    "example.com/stock.json": ("application/json", b'{"color": "#2060c0"}'),
    "example.org/": ("text/html", NEIGHBORS.encode()),
    "example.org/shared.png": ("image/png", picture(SAND)),
}
MOVED = {"example.com/old": "/soil"}

LOGIN = """<!doctype html><html lang="en"><title>The club</title>
<style>body { margin: 0; background: #e0c090 }
input, button { display: block; box-sizing: border-box; border: 0; height: 100px; width: 400px }
</style><form action="/login" method="post"><input name="name"><input type="password" name="word">
<button>Sign in</button></form></html>"""
MEMBERS = """<!doctype html><html lang="en"><title>Members</title>
<body style="margin: 0; background: #30a040"><h1>Welcome</h1></html>"""
SECRET = "session=4711"
FILES["example.com/club"] = ("text/html", LOGIN.encode())


def club(method: str, path: str, fields: dict[str, str], content: str) -> tuple[str, str, bytes] | None:
    """A part of the site that lets in only who has signed in and kept the cookie."""
    is_member = fields.get("cookie") == SECRET
    if (method, path) == ("POST", "/login"):
        assert fields["origin"] == "https://example.com"
        assert fields["content-type"] == "application/x-www-form-urlencoded"
        assert content == "name=me&word=pea", content
        return "303 See Other", f"Location: /members\r\nSet-Cookie: {SECRET}; Path=/; HttpOnly; Secure\r\n", b""
    if path == "/members":
        page = MEMBERS if is_member else LOGIN
        return "200 OK", "Content-Type: text/html\r\n", page.encode()
    return None


class Asking(Encrypted):
    def __init__(self, sequence: int):
        super().__init__(sequence)
        self.request = b""


class FakeSite(FakeGitHub):
    connection = Asking

    def __init__(self, address: str):
        super().__init__(address)
        self.visits: list[str] = []
        # What came with each visit.
        self.cookies: list[str] = []

    def talk(self, connection: Asking, data: bytes) -> tuple[bytes, bool]:
        before = len(self.requests)
        answer, is_closed = super().talk(connection, data)
        connection.request += b"".join(self.requests[before:])
        head, end, content = connection.request.partition(b"\r\n\r\n")
        size = re.search(rb"\r\nContent-Length: (\d+)", head)
        if is_closed or not end or len(content) < int(size[1] if size else 0):
            return answer, is_closed
        connection.tls.write(self.answer(connection.request.decode()))
        try:
            connection.tls.unwrap()
        except ssl.SSLWantReadError:
            pass
        return answer + connection.outgoing.read(), True

    def answer(self, request: str) -> bytes:
        head, _, sent = request.partition("\r\n\r\n")
        first, *lines = head.split("\r\n")
        method, path, _ = first.split(" ")
        fields = {name.lower(): value for name, value in (line.split(": ", 1) for line in lines)}
        address = fields["host"] + path
        self.visits.append(address)
        self.cookies.append(fields.get("cookie", ""))
        if answer := club(method, path, fields, sent):
            status, head, content = answer
        elif method != "GET":
            raise AssertionError(request)
        elif address in MOVED:
            status, head, content = "302 Found", f"Location: {MOVED[address]}\r\n", b""
        elif address in FILES:
            kind, content = FILES[address]
            status, head = "200 OK", f"Content-Type: {kind}\r\n"
        else:
            status, head, content = "404 Not Found", "", b""
        head = f"HTTP/1.1 {status}\r\n{head}Content-Length: {len(content)}\r\n\r\n"
        return head.encode() + content
