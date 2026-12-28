# Web pages

This cell shows one web page. Each page gets a cell of its own, without any rights. The cell only talks to the chat, which gives it files and input and gets a picture back. [ADR 0036](../../docs/adr/0036-web-pages-as-views.md) says why.

The engine is [Blitz](https://github.com/DioxusLabs/blitz). It reads HTML and CSS and draws them. If a person allows it for a page, its part `blitz-vibey-script` also runs JavaScript, with the engine [Boa](https://github.com/boa-dev/boa).

We build from the branch `evolos` of [our fork](https://github.com/Rothy/blitz). It holds only what is also open as a pull request at Blitz, so that we can use it earlier. What only EvolOS needs stays in this folder.

| File | Task |
|---|---|
| [`blitz.toml`](blitz.toml) | Repository, branch and commit of Blitz. The only place that names them |
| [`src/page.rs`](src/page.rs) | Reads, arranges and draws the page with Blitz |
| [`src/scripts.rs`](src/scripts.rs) | Runs the scripts of a page, brings their files and stops them at a limit |
| [`clock`](clock) | The clock that scripts read. It takes the place of the package `web-time` |
| [`src/view.rs`](src/view.rs) | Answers the chat with the messages in [`view.rs`](../../sdk/protocol/src/view.rs), which know nothing about Blitz |
| [`src/wishes.rs`](src/wishes.rs) | What a page asks for: files, links, forms and cookies |
| [`src/forms.rs`](src/forms.rs) | Writes down what a person entered into a form |
| [`src/reading.rs`](src/reading.rs) | Text and links for the AI |
| [`src/system.rs`](src/system.rs) | What Rust's `std` needs from a cell |
| [`tools/blitz.py`](../../tools/blitz.py) | Fetches, builds, checks and updates |

## Build

```text
python tools/blitz.py          builds the cell
python tools/blitz.py check    also checks and tests it
```

`tools/build.py` and `tools/check.py` call it by themselves. The first build takes about ten minutes, and an unchanged cell is not built again. It is a workspace of its own, so no other part of EvolOS gets a package from here.

## Update Blitz

```text
python tools/blitz.py update            takes the newest commit of the branch
python tools/blitz.py update NAME       takes this commit or tag
```

This changes `blitz.toml` and the versions of the packages, then builds and tests. If something fails, everything stays as it was. To go back to Blitz itself, change `blitz.toml` to `https://github.com/DioxusLabs/blitz.git` and `main`, then update.

The setting always names the commit, also for a tag, because a tag can move. The commit is read from the sources that were really compiled. The running cell writes it into the log and tells it to the chat.

## How it fits into a cell

Blitz needs `std`, and cells have none. Rust has a `std` for a system called `zkvm`, with one thread and only ten functions of its own. [`cell-target.json`](cell-target.json) names that system, and `system.rs` supplies the functions. The kernel got nothing new.

- Stable Rust only builds `std` with `RUSTC_BOOTSTRAP=1`. This can change with every version of Rust.
- `Instant::now()` stops the cell. The time comes from outside, also for scripts. They wait in no thread: `view.rs` wakes the page when a timer is due.
- Stylo, which Blitz uses for styles, does not compile for this system. `blitz.py` fetches the version that Blitz names, compares its checksum and changes four lines. If they are not there, the build stops and says so.

## Size and speed

`pages/simple.html` with 1920 x 1080 points, in QEMU with hardware acceleration on a Core i7-11850H:

| Built for | Program | Without JavaScript in it | First picture | After scrolling |
|---|---|---|---|---|
| Speed, `3` | not built | 13.9 MiB | 7.5 ms | 4 to 5 ms |
| **Size, `s`** | **13.4 MiB** | **8.4 MiB** | **11 ms** | **5 to 8 ms** |
| Smallest size, `z` | 11.3 MiB | 7.2 MiB | 13 ms | 8 to 10 ms |

The times are for a page without scripts. With a small script and `s`, the first picture takes 26 ms, and the page needs 11 MiB of memory instead of 8 MiB.

We use `s`. The boot program loads no file above 16 MiB.

## What pages cannot do yet

- Logins that need more than a form and cookies, sending files or more than 64 KiB, sound and video
- Logins across two names of one company, such as `app.` and `login.`, if cookies were allowed for each and not for the name above them
- Copy and paste in a field, and Enter in a form with several fields. Its button works
- Scripts cannot send anything with `fetch`. They have no `XMLHttpRequest`, no storage and no workers. They cannot open an address through `location` or change `document.title`, and scripts that a script adds do not run
- Text inside an empty input, the text of a missing picture and `<picture>`
- Distances to the left and right of parts within a line, and some lines that should wrap in a narrow window

## Only for Blitz

If Blitz goes, all of this can go too:

| What | Where |
|---|---|
| This folder with its own `Cargo.lock` | `views/page` |
| Building and updating | `tools/blitz.py`, and the lines with `PAGE` and `blitz` in `tools/build.py` and `tools/check.py` |
| The patch of `web-time` | `views/page/clock` and `Cargo.toml` there |
| Fetched sources of Blitz and Stylo, results of the build, `dlltool.exe` on Windows | `target/page` |
| Parts of the Rust toolchain: `rust-src`, and `llvm-tools` on Windows | `rustup component remove rust-src llvm-tools` |
| Jobs at GitHub | `page` in `.github/workflows/checks.yml`, and `.github/workflows/blitz.yml` |
| Two lines about licenses | `LICENSING.md` |
