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

**A page that crashes takes nothing with it.** Each open view has a cell of its own, at most four at a time. It has no rights and one channel, to the chat. If it crashes or does not answer for 20 seconds, only this view ends, and the chat offers to open it again. The chat keeps the header and Escape for itself, so there is always a way out. Only while a person [operates another computer](0073-operate-another-evolos.md#mouse-and-keyboard), Escape goes to that computer, and Control + Escape leads out.

**The contract does not know the engine.** The messages in [`view.rs`](../../sdk/protocol/src/view.rs) carry an address, files, a size and input to the cell. Back come a picture in shared memory, a title, an icon, text with links, and wishes: "load this file", "open this link". The cell cannot do any of that by itself.

**A person can allow JavaScript, for each page.** Scripts are code of strangers. The proposal was to run them only in the cell of their page, with few rights and a switch for each page. On 2026-12-27 the user answered: "Ja das ist gut Deine Idee, mach das so" (yes, your idea is good, do it like that). So these rules hold:

- The engine is the one that Blitz brings, in `blitz-vibey-script`. The cell gets no right for it. A page without scripts does not start it.
- Scripts are off. Only the button **JavaScript** above the page switches them on, no model and no page. EvolOS keeps the choice with the page and loads the page again. A page on another site does not get it, also if a link leads there.
- What a script requests follows the same rules as the page: HTTPS with GET, only sites the person agreed to, no address in the home network, and cookies only if the person allowed them. Such requests count among the files of the page.
- A script keeps nothing but cookies, if the person allowed them. It knows the page, the time and the size of its window, but not the chat, other views, the clipboard, or keys that the page does not get anyway.
- A script alone cannot open another page. That takes a click or a key of the person.

**A script that does too much ends, and the page stays.** After ten million passes of a loop or 400 calls within calls, all scripts of the page stop. The page stays readable, and the header says so. Timers run at most as often as the page is drawn, and never while nobody sees it. The engine cannot stop everything: many short loops one after the other, endless promises, a very expensive regular expression or memory without end last until the memory is used up or the cell has not answered for 20 seconds. Then the cell ends, and EvolOS switches the scripts of this page off, loads it again and says so.

**Views that a model built run the same way.** They calculated and drew in the cell of the chat, so an error in our interpreter could end the conversation. Now the chat starts a cell for each of them, with the same messages. It hands over the description once, and nothing else can be loaded. The chat still tries a new view in parts before it opens it, with limits for steps and memory.

**What a view says is content.** While a person writes in the line below a view, the chat asks for its text at most once a second. It keeps 64 KiB, removes control characters and everything that looks like the frame around the text. A model uses a view step by step, by the names of its elements. The next step waits for the answer to the last one, and after three seconds without one, or when the view ends, the model stops there. A model can only read web pages so far. It gets their text, but not what a person has written into a field.

**A person agrees to each site before anything is loaded.** A site is a name with everything below it, such as `example.com` with `www.example.com`. Files of a page from other sites are left out until the person agrees to those too. A link to another site asks again and counts until the view is closed. A model can open pages that the person keeps, by their name, but no address that it made up.

**The list of allowed servers stays closed for everybody else.** The cell `web` runs the same program as `fetcher`, and only the chat can reach it. Only for this cell, `network` opens connections to sites that the chat named, on port 443 and never at an address in the home network. The `fetcher` that gets models and shares views keeps its fixed list.

**Pages are for use, with everything they can do, as far as possible.** This ADR first said that pages are only read. On 2026-12-28 the user took that back: "Die Idee ist Seiten als Views verwendbar zu machen, möglichst im gesamtem Funktionsumfang" (the idea is to make pages usable as views, if possible with all of their functions). What is missing is a gap that we close, and no rule. This is where it stands:

- A person writes into the fields of a page. Forms that put everything into the address work, such as a search. A form to another site asks first, like a link.
- Forms also send their content, with POST, at most 64 KiB and without files. To another site, a question names it first, because what somebody entered goes there. That a person agreed to files from that site does not count as an answer. Loading a page again or going back never sends anything a second time.
- Logins work on pages that need no more than that: "Anmeldungen will ich auch" (I want logins too). Many large sites sign in with scripts that Blitz cannot run yet.

**A server that sends a page on to another site begins a new page.** That one gets a cell of its own and its own choices for scripts and cookies, and the header names it. Otherwise it would act in the name of the first site. The same holds for each link to another site: what a site did to its cell does not reach the next one.

**Cookies are off, and a person allows them for each page.** The user suggested that on 2026-12-28: "Cookies könnten wir aus lassen. Vielleicht per view die Einstellung an / aus?" (we could leave cookies off, maybe with a setting per view). So these rules hold:

- Only the button **Cookies** above the page switches them on, and EvolOS keeps the choice with the page. A page on another site does not get it. Only if the kept page itself sends on to a login elsewhere, the button counts for both, because nobody would ever see the first one. If a login fails without them, the header says why.
- The chat holds the cookies, for each kept page apart. No other page can use them, also not one of the same site. They go only to the site that they were allowed for and to what is below it, and never to other sites whose files a page loads. If another site leads there, only those go along that the server allows for it: with a link most of them, and with what a form there sends only those marked for that.
- The cell of the page gets no cookies, unless its scripts may run. Even then it does not get those that the site hides from scripts, and mostly those hold the login.
- They stay in memory. Switched off, they are gone, and so they are when EvolOS ends. On the stick, whoever finds it would be signed in. Keeping them needs encryption first, and is not decided.

The server learns the address of the PC and that EvolOS asks. A page may load 200 files, 8 MiB each and 32 MiB together.

**A page is kept like any other view.** With its first picture it gets a name, an icon and a place in the menu. The stick keeps the address and the sites the person agreed to, not the content. Every opening loads it again.

**The size decides how we build it.** With `s`, the program has 13.4 MiB, 5 MiB of them for JavaScript. The boot program loads no file above 16 MiB, so a program built for speed would no longer fit: it had 13.9 MiB before JavaScript was in it, and saved only 4 ms for the first picture. The [numbers](../../views/page/README.md#size-and-speed) also show that a page without scripts is as fast as before and needs no more memory for its content.

**Updates come as pull requests.** Every week a [workflow](../../.github/workflows/blitz.yml) takes the newest commit of the branch, builds it, runs all checks and starts EvolOS with it. Only then it opens a pull request, and a person merges. The running cell says from which commit it was built, in the log and in the overview of the cells, and a test compares that with `blitz.toml`.

## Alternatives

- **Servo.** It is more complete, but needs threads, files, sockets, a graphics card and a JavaScript engine in C++. A cell offers none of that.
- **An engine of our own.** It could be tiny, and would show a few pages well and most of them badly.
- **Pages drawn by a server.** The PC would need nothing, and somebody else would see everything that is read.
- **Views of a model in the chat, as before.** They need no start and no memory of their own. But their programs come from a model or from strangers, like a page.
- **One cell for all pages.** That saves memory, but one bad page would end the others and could read them.
- **Opening the list of servers for the `fetcher`.** That saves a cell of 16 MiB. Then an error there could send a key or a shared view to any server.
- **Blitz itself instead of a fork.** Improvements would wait until a release there. A fork with changes of our own would drift away, so ours may not have any.
- **A second program for pages with scripts.** Pages without them would need 5 MiB less each. But EvolOS would build, test and keep two almost equal programs, and one is small and fast enough.
- **Asking for each file.** Pages load dozens of them. Nobody would read the questions.

## Consequences

- A build from nothing needs about ten minutes more. An unchanged cell is not built again.
- Stable Rust builds `std` for a cell only with a switch that can change in any version.
- A view that ended starts from the beginning. What was entered in it is gone.
- What a model reads can be one second old.
- Pages that need JavaScript stay empty or show a part until a person allows it. The engine knows only a part of what browsers offer, so some stay empty even then.
- Only servers that know TLS 1.3 can be reached.
- Text and links of a page come from strangers. Whoever gives them to a model has to mark them as content.
