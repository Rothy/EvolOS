"""Tests how the website is built, with a small wiki of its own."""

import shutil
import sys
import tempfile
import unittest
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "website"))

import build  # noqa: E402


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
        used |= {part.split(")")[0] for part in (build.HERE / "home.md").read_text(encoding="utf-8").split("(wiki:")[1:]}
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


if __name__ == "__main__":
    unittest.main()
