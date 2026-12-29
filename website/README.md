# Website

Builds evolos.org as plain files, without JavaScript. Nothing is written twice: most pages come from texts that exist anyway.

| Page | Comes from |
|---|---|
| Home | [`home.md`](home.md). Each heading is a question, the text below it the answer |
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
- **The look:** [`style.css`](style.css) on top of [Bootstrap](../vendor/bootstrap). Colors and fonts are those of EvolOS, from [`style.rs`](../elements/src/style.rs).

The build stops if a link inside the website leads nowhere. Test the program with `python tests/website_test.py`.

## Before it goes live

`--live` lets search engines in. It needs an imprint in `website/imprint.md`, which does not exist yet. The website is not online.
