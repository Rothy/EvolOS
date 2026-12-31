"""Tests how the website is built, with a small wiki of its own."""

import base64
import http.server
import io
import json
import re
import shutil
import sys
import tempfile
import threading
import unittest
import urllib.error
from unittest import mock
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "website"))

import build  # noqa: E402
import notify  # noqa: E402
import pictures  # noqa: E402
from shrink import Used, shrink  # noqa: E402


class Website(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.folder = Path(tempfile.mkdtemp())
        wiki = cls.folder / "wiki"
        (wiki / "images").mkdir(parents=True)
        cls.site = build.Site(wiki, cls.folder / "site", live=False)
        for name in cls.site.by_wiki:
            (wiki / f"{name}.md").write_text(f"# {name}\n\n[[Embedded]]\n\n# Second\n\n<script>alert(1)</script>\n", encoding="utf-8")
        used = {page["picture"] for page in cls.site.pages if "picture" in page}
        used |= {name for file in build.HERE.glob("*.md") for name in re.findall(r"\(wiki:([^)]+)\)", file.read_text(encoding="utf-8"))}
        used.add("chat.png")
        for name in used:
            shutil.copyfile(ROOT / "docs/images/chat.png", wiki / "images" / name)
        cls.site.build()

    @classmethod
    def tearDownClass(cls) -> None:
        shutil.rmtree(cls.folder)

    def page(self, address: str) -> str:
        return (self.site.out / address / "index.html").read_text(encoding="utf-8")

    def test_every_link_leads_somewhere(self) -> None:
        self.assertEqual(build.problems(self.site.out), [])

    def test_a_broken_link_is_found(self) -> None:
        file = self.site.out / "broken.html"
        file.write_text('<h1>x</h1><a href="/nothing/">x</a><a href="/docs/#nothing">x</a>', encoding="utf-8")
        self.assertEqual(len(build.problems(self.site.out)), 2)
        file.unlink()

    def test_two_pictures_with_one_name_stop_the_build(self) -> None:
        wiki = self.folder / "two"
        (wiki / "images").mkdir(parents=True)
        shutil.copyfile(ROOT / "docs/images/chat.png", wiki / "images/chat.png")
        site = build.Site(wiki, self.folder / "two-site", live=False)
        site.picture("wiki:chat.png", None)
        site.picture("docs/images/chat.png", PurePosixPath("."))
        with (wiki / "images/chat.png").open("ab") as file:
            file.write(b"other")
        with self.assertRaises(SystemExit):
            site.picture("docs/images/chat.png", PurePosixPath("."))

    def test_search_engines_hear_only_of_changed_pages(self) -> None:
        before, now = self.folder / "before", self.folder / "now"
        for folder, texts in ((before, {"": "a", "same": "b", "gone": "c"}), (now, {"": "new", "same": "b", "added": "d", "hidden": '<meta name="robots" content="noindex">'})):
            for address, text in texts.items():
                (folder / address).mkdir(parents=True, exist_ok=True)
                (folder / address / "index.html").write_text(text, encoding="utf-8")
        self.assertEqual(notify.changes(before, now), [f"{build.SITE}/", f"{build.SITE}/added/", f"{build.SITE}/gone/"])
        self.assertEqual(notify.changes(now, now), [])

    def test_the_workflow_keeps_folders_and_lists_apart(self) -> None:
        workflow = (ROOT / ".github/workflows/website.yml").read_text(encoding="utf-8")
        folders = set(re.findall(r"mkdir -p target/website/(\S+)", workflow))
        lists = set(re.findall(r"> \.\./(\S+)", workflow))
        self.assertTrue(folders and lists)
        self.assertEqual(folders & lists, set())

    def test_a_notice_carries_the_key(self) -> None:
        with mock.patch("urllib.request.urlopen") as call:
            call.return_value.__enter__.return_value.status = 202
            self.assertEqual(notify.send([f"{build.SITE}/"]), 202)
        order = json.loads(call.call_args.args[0].data)
        self.assertEqual(order, {"host": "evolos.org", "key": build.INDEX_KEY, "urlList": ["https://evolos.org/"]})

    def test_every_device_has_a_page_and_is_listed(self) -> None:
        self.assertTrue(self.site.devices)
        for folder, device in self.site.devices:
            address = self.site.device_address(folder)
            self.assertIn(build.SAFETY, self.page(address))
            self.assertIn(f'href="/{address}/"', self.page("upcycling"))
            self.assertIn(f'href="/{address}/"', self.page(""))

    def test_links_lead_to_the_page_or_to_github(self) -> None:
        base = PurePosixPath("docs")
        self.assertEqual(self.site.link("usb-stick.md#what-you-need", base), "/docs/usb-stick/#what-you-need")
        self.assertEqual(self.site.link("../README.md#what-works-today", base), "/status/")
        self.assertEqual(self.site.link(f"{build.WIKI}/Places", base), "/features/automation/")
        self.assertEqual(self.site.link("../LICENSE", base), f"{build.CODE}/blob/main/LICENSE")
        with self.assertRaises(SystemExit):
            self.site.link("nothing.md", base)

    def test_the_wiki_cannot_bring_code(self) -> None:
        self.assertNotIn("<script>alert", self.page("features/automation"))
        self.assertIn("&lt;script&gt;", self.page("features/automation"))

    def test_search_engines_stay_out_until_it_is_live(self) -> None:
        self.assertIn('content="noindex"', self.page(""))
        self.assertIn("Disallow: /", (self.site.out / "robots.txt").read_text(encoding="utf-8"))

    def test_pages_name_their_subject_and_bring_answers(self) -> None:
        for page in self.site.pages:
            text = self.page(page["address"])
            if "headline" in page:
                self.assertIn(f">{page['headline']}</h1>", text)
                self.assertIn(f">{page['section']}</h2>", text)
            if "lead" in page:
                self.assertIn('</h1><p class="lead">', text)
            self.assertEqual('id="questions"' in text, "answers" in page)
            self.assertNotIn("{{", text)
            if "answers" in page or page.get("handbook"):
                self.assertNotIn("Search:", text)

    def test_the_list_of_models_is_the_one_of_evolos(self) -> None:
        for model in json.loads((ROOT / "services/library/models.json").read_text(encoding="utf-8"))["models"]:
            self.assertIn(model["name"], self.page("local-ai-old-pc"))

    def test_a_date_is_shown_only_if_git_knows_it(self) -> None:
        # The wiki of this test has no history.
        self.assertNotIn("Last changed on", self.page("computers"))
        with mock.patch.object(build, "history", return_value={"docs/plan.md": "2026-12-03", "docs/plan.md.old": "2026-12-09"}):
            self.assertEqual(build.changed(ROOT, "docs/plan.md"), "2026-12-03")
            self.assertEqual(build.changed(ROOT, "docs"), "2026-12-09")
            self.assertEqual(build.changed(ROOT, "embedded"), "")
        self.assertIn("Last changed on 3 December 2026", re.sub(r"</?time[^>]*>", "", self.site.article("", "2026-12-03")))

    def test_search_engines_and_models_get_an_overview(self) -> None:
        about = json.loads(re.search(r'<script type="application/ld\+json">(.*?)</script>', self.page("security"))[1])
        self.assertEqual([part["@type"] for part in about["@graph"]], ["Organization", "WebPage", "BreadcrumbList"])
        overview = (self.site.out / "llms.txt").read_text(encoding="utf-8")
        # Only the PC that publishes the website has an imprint.
        for address in {address for address, _ in self.site.addresses[1:]} - {f"{build.SITE}/imprint/"}:
            self.assertIn(f"({address})", overview)

    def test_the_style_sheet_keeps_what_the_pages_use(self) -> None:
        style = (
            '@charset "UTF-8";/*! License */:root{--a:1}.used,.gone{color:red}.used:not(.gone):hover{top:0}ul.used>li{top:0}'
            '.used::before{content:"}"}@media (min-width:9px){.gone{top:0}}@media print{.used{animation:turn 1s}}'
            "[data-gone] .used{top:0}@keyframes turn{to{top:0}}@keyframes gone{to{top:0}}"
        )
        self.assertEqual(
            shrink(style, Used(['<ul class="used"><li>'])),
            "/*! License */\n:root{--a:1}.used{color:red}.used:not(.gone):hover{top:0}ul.used>li{top:0}"
            '.used::before{content:"}"}@media print{.used{animation:turn 1s}}@keyframes turn{to{top:0}}',
        )
        whole = (self.site.out / "style.css").read_text(encoding="utf-8")
        for needed in ("Bootstrap", ".container", ".btn-primary", ".breadcrumb-item", ".table-responsive", ".visually-hidden-focusable", ".hero"):
            self.assertIn(needed, whole)


class Pictures(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.folder)
        self.asked: list[tuple[str, dict]] = []
        self.content = b"RIFF\0\0\0\0WEBPsmall"
        test = self

        class Service(http.server.BaseHTTPRequestHandler):
            def do_POST(self) -> None:
                test.asked.append((self.headers["Authorization"], json.loads(self.rfile.read(int(self.headers["Content-Length"])))))
                content = base64.b64encode(test.content).decode()
                body = json.dumps({"variants": [{"width": wide, "content": content} for wide in (1200, 480)]}).encode()
                self.send_response(201)
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_: object) -> None:
                pass

        server = http.server.HTTPServer(("127.0.0.1", 0), Service)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.address = f"http://127.0.0.1:{server.server_port}"
        self.file = ROOT / "docs/images/chat.png"

    def make(self) -> int:
        return pictures.make(self.file.read_bytes(), "id", "secret", self.folder, self.address)

    def test_a_picture_gets_its_small_versions(self) -> None:
        self.assertEqual(pictures.versions(self.file, self.folder), {})
        self.assertEqual(self.make(), 2)
        self.assertEqual(list(pictures.versions(self.file, self.folder)), [480, 1200])
        who, order = self.asked[0]
        self.assertEqual(base64.b64decode(who.removeprefix("Basic ")), b"id:secret")
        self.assertEqual(base64.b64decode(order["content"]), self.file.read_bytes())

    def test_the_page_offers_them_to_the_browser(self) -> None:
        self.make()
        site = build.Site(self.folder, self.folder / "site", live=False)
        with mock.patch.object(build, "versions", lambda file: pictures.versions(file, self.folder)):
            text = site.image("docs/images/chat.png", PurePosixPath("."), "A chat", True)
        self.assertIn('srcset="/images/chat-480.webp 480w, /images/chat-1200.webp 1200w, /images/chat.png 1920w"', text)
        self.assertTrue((self.folder / "site/images/chat-1200.webp").is_file())

    def run_main(self, count: int, *options: str, answers: list | None = None) -> tuple[mock.Mock, str]:
        images = self.folder / "site/images"
        images.mkdir(parents=True, exist_ok=True)
        for number in range(count):
            (images / f"{number:02}.png").write_bytes(b"picture %d" % number)
        with (
            mock.patch.object(pictures, "TARGET", self.folder), mock.patch.object(pictures, "PAUSE", 0),
            mock.patch.object(pictures, "place", lambda picture: self.folder / "none"),
            mock.patch.object(pictures, "make", side_effect=answers or [5] * count) as make,
            mock.patch.dict("os.environ", APIZONE_KEY_ID="id", APIZONE_SECRET="secret"),
            mock.patch("sys.argv", ["pictures.py", "--go", *options]), mock.patch("builtins.print"),
        ):
            try:
                pictures.main()
                return make, ""
            except SystemExit as end:
                return make, str(end)

    def test_too_many_new_pictures_wait_for_a_person(self) -> None:
        self.assertEqual(self.run_main(pictures.MOST)[0].call_count, pictures.MOST)
        make, end = self.run_main(pictures.MOST + 1)
        self.assertEqual(make.call_count, 0)
        self.assertIn("Nothing was sent", end)
        self.assertEqual(self.run_main(pictures.MOST + 1, "--most", "11")[0].call_count, 11)

    def test_a_refused_picture_does_not_hold_back_the_others(self) -> None:
        def answer(code: int) -> urllib.error.HTTPError:
            return urllib.error.HTTPError("", code, "", None, io.BytesIO(b"{}"))

        make, end = self.run_main(3, answers=[answer(422), 5, 5])
        self.assertEqual((make.call_count, end), (3, "1 pictures were refused, the others are ready"))
        make, end = self.run_main(3, answers=[answer(403), 5, 5])
        self.assertEqual(make.call_count, 1)
        self.assertIn("403", end)

    def test_larger_or_wrong_versions_are_not_used(self) -> None:
        self.content = b"<html>"
        with self.assertRaises(SystemExit):
            self.make()
        self.assertEqual(pictures.versions(self.file, self.folder), {})
        self.content = b"RIFF\0\0\0\0WEBP" + bytes(self.file.stat().st_size)
        self.make()
        self.assertEqual(pictures.versions(self.file, self.folder), {})


if __name__ == "__main__":
    unittest.main()
