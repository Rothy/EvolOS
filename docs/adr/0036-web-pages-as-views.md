# ADR 0036: Web pages are views, each in a cell of its own

- **Status:** Accepted
- **Date:** 2026-12-27
- **Builds on:** [ADR 0006](0006-abilities-elements-views.md), [ADR 0017](0017-drivers-from-the-internet.md), [ADR 0034](0034-views-that-stay.md)

## Context

People want to keep pages they use every day next to the views that a model built for them. A page needs an engine for HTML and CSS, which is larger than everything else in EvolOS together. It reads what strangers wrote, so it is also the part that an attacker would try first.

## Decision

**The engine is [Blitz](https://github.com/DioxusLabs/blitz).** It is written in Rust, comes in packages that we can leave out, draws on the processor alone and needs one thread. We tried it in a cell first, and the kernel needed nothing new. How it fits into a cell, and what belongs only to it, is in [`views/page`](../../views/page/README.md).

**We build from a fork that only waits for Blitz.** Its branch `evolos` holds what is also open as a pull request there, and nothing else. EvolOS names a commit, never a branch, and a tag that was used once does not move. What only EvolOS needs stays here. One file, [`blitz.toml`](../../views/page/blitz.toml), names the repository, the branch and the commit, so going back to Blitz itself is a change of that file.

**EvolOS always follows this fork.** The user decided that on 2026-12-27. Each new tag comes in through `tools/blitz.py update`, which builds and tests it. If a test fails, the last commit stays.

**A page that crashes takes nothing with it.** Each open view has a cell of its own, at most four at a time. It has no rights and one channel, to the chat. If it crashes or does not answer for 20 seconds, only this view ends, and the chat offers to open it again. The chat keeps the header and Escape for itself, so there is always a way out.

**The contract does not know the engine.** The messages in [`view.rs`](../../sdk/protocol/src/view.rs) carry an address, files, a size and input to the cell. Back come a picture in shared memory, a title, an icon, text with links, and wishes: "load this file", "open this link". The cell cannot do any of that by itself. Scripts can be allowed for each page, and today EvolOS allows them for none.

**JavaScript comes with Blitz, as the next package. It is not built yet.** Scripts are code of strangers. The proposal was to run them only in a cell of their page, with few rights and a switch for each page. On 2026-12-27 the user answered: "Ja das ist gut Deine Idee, mach das so" (yes, your idea is good, do it like that). So these rules hold:

- The engine is the one that Blitz brings, in `blitz-vibey-script`. The cell gets no right for it.
- Scripts are off. A person switches them on for one page, and EvolOS keeps the choice with that page.
- An endless loop or too much memory ends the script and not the cell.
- What a script requests follows the same rules as the page: HTTPS with GET, no address in the home network, no cookies.
- The program stays below the 16 MiB that the boot program loads.

**Views that a model built run the same way.** They calculated and drew in the cell of the chat, so an error in our interpreter could end the conversation. Now the chat starts a cell for each of them, with the same messages. It hands over the description once, and nothing else can be loaded. The chat still tries a new view in parts before it opens it, with limits for steps and memory.

**What a view says is content.** While a person writes in the line below a view, the chat asks for its text at most once a second. It keeps 64 KiB, removes control characters and everything that looks like the frame around the text. A model uses a view step by step, by the names of its elements. The next step waits for the answer to the last one, and after three seconds without one, or when the view ends, the model stops there. Pages can only be read.

**A person agrees to each site before anything is loaded.** A site is a name with everything below it, such as `example.com` with `www.example.com`. Files of a page from other sites are left out until the person agrees to those too. A link to another site asks again and counts until the view is closed. A model can open pages that the person keeps, by their name, but no address that it made up.

**The list of allowed servers stays closed for everybody else.** The cell `web` runs the same program as `fetcher`, and only the chat can reach it. Only for this cell, `network` opens connections to sites that the chat named, on port 443 and never at an address in the home network. The `fetcher` that gets models and shares views keeps its fixed list.

**Pages are only read.** Requests are HTTPS with GET, without cookies, forms or logins. The server learns the address of the PC and that EvolOS asks. A page may load 200 files, 8 MiB each and 32 MiB together.

**A page is kept like any other view.** With its first picture it gets a name, an icon and a place in the menu. The stick keeps the address and the sites the person agreed to, not the content. Every opening loads it again.

**The size decides how we build it.** With `s`, the program has 8.4 MiB and draws a first picture in 11 ms. Built for speed it has 13.9 MiB and needs 7.5 ms. The boot program loads no file above 16 MiB, and nobody sees the difference of 4 ms.

**Updates come as pull requests.** Every week a [workflow](../../.github/workflows/blitz.yml) takes the newest commit of the branch, builds it, runs all checks and starts EvolOS with it. Only then it opens a pull request, and a person merges. The running cell says from which commit it was built, in the log and in the overview of the cells, and a test compares that with `blitz.toml`.

## Alternatives

- **Servo.** It is more complete, but needs threads, files, sockets, a graphics card and a JavaScript engine in C++. A cell offers none of that.
- **An engine of our own.** It could be tiny, and would show a few pages well and most of them badly.
- **Pages drawn by a server.** The PC would need nothing, and somebody else would see everything that is read.
- **Views of a model in the chat, as before.** They need no start and no memory of their own. But their programs come from a model or from strangers, like a page.
- **One cell for all pages.** That saves memory, but one bad page would end the others and could read them.
- **Opening the list of servers for the `fetcher`.** That saves a cell of 16 MiB. Then an error there could send a key or a shared view to any server.
- **Blitz itself instead of a fork.** Improvements would wait until a release there. A fork with changes of our own would drift away, so ours may not have any.
- **Asking for each file.** Pages load dozens of them. Nobody would read the questions.

## Consequences

- A build from nothing needs about ten minutes more. An unchanged cell is not built again.
- Stable Rust builds `std` for a cell only with a switch that can change in any version.
- A view that ended starts from the beginning. What was entered in it is gone.
- What a model reads can be one second old.
- Pages that need JavaScript stay empty or show a part until that package is built.
- Only servers that know TLS 1.3 can be reached.
- Text and links of a page come from strangers. Whoever gives them to a model has to mark them as content.
