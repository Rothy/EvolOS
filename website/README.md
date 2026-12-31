# Website

Builds evolos.org as plain files, without JavaScript. Nothing is written twice: most pages come from texts that exist anyway.

| Page | Comes from |
|---|---|
| Home | [`home.md`](home.md). Each heading is a question, the text below it the answer |
| Build with AI | [`build-with-ai.md`](build-with-ai.md) |
| Remote maintenance | [`remote-maintenance.md`](remote-maintenance.md) |
| Local AI on an old PC | [`local-ai-old-pc.md`](local-ai-old-pc.md), with the [models of EvolOS](../services/library/models.json) |
| Each device | [`upcycling/`](../upcycling). A new folder there is a new page |
| Tour, computers, embedded, upcycling, automation, device management, security | The [wiki](https://github.com/Rothy/EvolOS/wiki), which search engines may not read at GitHub |
| What works today | The [readme](../README.md#what-works-today) |
| Questions and answers | The [handbook](../sdk/handbook/README.md) |
| Documentation | The files named in [`pages.toml`](pages.toml) |

## See it on your PC

```text
python -m pip install -r website/requirements.txt
python website/build.py --serve
```

Then open http://localhost:8080. The files are in `target/website/site`.

## Change it

- **A text:** change it where it comes from.
- **A new page:** add it to `pages.toml`, with a title and a description for search engines. The menu is `MENU` in [`build.py`](build.py). A page below `features/` appears in its list by itself.
- **A title that names the subject of a wiki page:** `headline` and `section` in `pages.toml`.
- **The sentence below a title, and the answers at the end of a page:** `lead` and `answers` in `pages.toml`. The answers are topics of the handbook.
- **The look:** [`style.css`](style.css) on top of [Bootstrap](../vendor/bootstrap). Colors and fonts are those of EvolOS, from [`style.rs`](../elements/src/style.rs).

The build leaves out what the pages do not use of Bootstrap. It takes the day of the last change from git, so a copy with only the last commit shows no days. It also writes `sitemap.xml` for search engines and `llms.txt` for AI models.

The build stops if a link inside the website leads nowhere. Test the program with `python tests/website_test.py`.

## Small pictures

A page loads faster with small versions of its pictures. [`pictures.py`](pictures.py) gets them from [APIzone](https://apizone.eu), a paid service of the maintainer. Only the person who publishes the website needs it. Without them, the build takes the pictures as they are.

```text
python website/build.py
python website/pictures.py
python website/pictures.py --go
python website/build.py
```

Without `--go`, it only says which pictures are new. With it, it sends them and needs the key in the environment variables `APIZONE_KEY_ID` and `APIZONE_SECRET`. The versions stay in `target/website/pictures`, so each picture is sent only once. If more than ten are new, it sends none until a person has looked and allows more with `--most`.

## How it gets online

[`website.yml`](../.github/workflows/website.yml) builds and publishes the website after each change to `main` or to the wiki. A new version is there after a few minutes, a picture that replaces another one after up to two hours. GitHub does not report a change of the wiki that is only a picture: it goes online with the next change of a page or of `main`. If a link leads nowhere, the build stops and the website stays as it was.

The files are in a storage account at Azure, behind Azure Front Door. The workflow logs in without a password and can change only these files. It also makes the small versions of new pictures, with a key that only it and the maintainer can read. If that fails, the website shows the pictures as they are.

At the end, [`notify.py`](notify.py) tells search engines through [IndexNow](https://www.indexnow.org) which pages changed. Google does not take part and reads the sitemap.

`--live` lets search engines in. It needs an imprint in `website/imprint.md`. That file is not in the repository, because it names the person who runs evolos.org. Whoever publishes a copy of the website writes their own, and changes [`privacy.md`](privacy.md) to what is true there.
