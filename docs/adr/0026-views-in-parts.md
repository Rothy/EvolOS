# ADR 0026: A strong model builds a view from separate parts, with programs of its own

- **Status:** Accepted
- **Date:** 2026-12-26
- **Changes:** [ADR 0006](0006-abilities-elements-views.md), [ADR 0020](0020-views-by-the-model.md), [ADR 0024](0024-sharing.md)

## Context

[ADR 0020](0020-views-by-the-model.md) lets a model describe a view as one JSON object made of fixed elements. That format was made for the small model on this PC, and it keeps such a model from mistakes. A strong model got the same format, and with it the same limits. A user asked Mistral for Solitaire and got a list of texts: the format knows no cards, no piles, no free placement, no dragging and no functions.

The parts from [ADR 0006](0006-abilities-elements-views.md) were also missing. A view was one object. Its look, its logic and what it uses from outside could not be told apart, and sharing showed one long JSON.

We asked Mistral Flash for the same wishes in a format of separate parts. It built a board for tasks and a complete Solitaire with piles, dragging, undo and hints, each in the first answer.

## Decision

**A view consists of parts.** Each one is a text of its own, and people can read, change and share it alone.

| Part | What it is | Language |
|---|---|---|
| View | What is seen, the values, and what happens when the user does something | JSON |
| Element | How one kind of thing looks, such as a card. It knows only its parameters | JSON |
| Process | A function with one clear job | A part of JavaScript |
| Ability | What the view uses from outside, such as the time | A name. The code is reviewed and part of EvolOS |

**A view can have a board,** a free area for shapes, texts and own elements. Things on it can be pressed, dragged, dropped and glide to a new place. A view with a board gets the whole window.

**Processes are programs, and EvolOS runs them itself.** Our interpreter is written in Rust and knows the part of JavaScript that models and people use for logic. A program has values, functions and arithmetic. It has no way to memory, devices, files or the network. It reaches the outside only through an ability that the view names and that EvolOS offers. Steps, memory and depth are limited, so an endless loop ends with a message and not with a frozen PC.

**EvolOS tries a new view before it opens it.** It reads all parts, opens the view, draws it and presses everything once. If something fails, the model gets the message and can correct its answer, at most twice.

**The result decides which format a model gets.** Every model on another computer is asked for parts first. If a model at home answers without parts, or its view still fails after two corrections, it is asked again in the format of ADR 0020 with a schema. Nobody keeps a list of models that are good enough.

**The model on this PC keeps the format of ADR 0020,** and so does the catalog that is made for it. It cannot write programs of this length, and the guide that checks each of its tokens has no meaning for free text. Both formats use the same elements, the same drawing and the same screen.

**Sharing goes by parts.** The user sees every part with its kind and chooses which ones to send. Choosing the view also chooses what it needs. An element or a process can also be sent alone. In the catalog each view is a folder with one file for each part.

There is no element, instruction or template for a certain game or tool. What a model can build, it builds from the general parts.

## Alternatives

- **More elements in the old format,** such as cards and piles. That is a finished tool in disguise, and the next wish needs another one.
- **HTML and JavaScript in a browser engine.** Models write it best. An engine is larger than everything in EvolOS together, and its attack surface is the largest there is.
- **An existing JavaScript engine in Rust.** Boa and others need the standard library or bring the whole language with regular expressions, dates and garbage collection. We need a small part of it with hard limits.
- **WebAssembly.** Right for heavy abilities later. Nobody can read it, and a model would need a compiler.
- **Calculations without functions,** as before. Every game and many tools need loops and rules in one place.

## Consequences

- There are two formats, two checkers and two instructions. They stay as long as a model on this PC cannot write the new one.
- We maintain an interpreter. It is tested against the results of a real JavaScript engine.
- The programs run in the cell of the chat. A mistake in our interpreter would reach what this cell can: the screen of the chat and the words in it. Since [ADR 0036](0036-web-pages-as-views.md), each open view has its own cell, and only the trial before that runs in the chat.
- Whoever opens a shared view runs a program of somebody else. It can calculate wrongly or look ugly, and the user can close it at any time.
- A view in parts can only be changed by a model that writes parts. If none is there, EvolOS says so.
- An answer is about ten times as long as before, so building takes one to three minutes.
