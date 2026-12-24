# ADR 0019: Setup is a view, not a wizard

- **Status:** Accepted
- **Date:** 2026-12-24

## Context

A PC needs a few answers before it is really yours: keyboard, time zone, language model, network. EvolOS had buttons for some of them in the header of the chat and commands for others. Installers usually ask everything in a row before anything works.

## Decision

- **EvolOS Setup is one view with all settings.** It opens by itself when EvolOS starts and nobody has finished it yet, and later through the gear at the top right. Closing it leads to the chat.
- **Nothing in it is required.** Every setting has a default that works, also without a network. One button starts the chat right away.
- **The setting `setup` says that it was finished.** The storage tells when it has sent everything that was saved, so Setup never flashes up for somebody who has finished it. It also does not open once somebody has begun to write in the chat.
- **It has these parts:** keyboard, time zone, language model, network, hardware and drivers, where EvolOS runs, and power. The button for shutting down moves here from the header. The commands in the chat stay.
- **It is the second view beside the chat,** which [ADR 0004](0004-chat-as-the-desktop.md) left open. One view fills the screen at a time. Both still run in the same cell. A cell for each view, as in [ADR 0006](0006-abilities-elements-views.md), needs a display that knows more than one window.

### Where EvolOS runs

- Setup shows that EvolOS runs from the stick, and all disks of the PC with what is on them.
- **Fixed rules judge the disks, not the language model.** A disk is only recommended if enough of it was read to know that it is empty, and if it is large enough. A disk with contents, one that cannot be read, and the one EvolOS started from are never recommended. The language model may explain the result, but it neither chooses a disk nor agrees to anything.
- **Installing comes later.** It erases a disk, so it needs a driver that may write, and a question that names the disk, its size and its contents, answered at the PC itself. Once installed, EvolOS stays on that disk.

## Consequences

- Whoever cannot save on the stick sees Setup at every start.
- The header has more room, and the chat has fewer settings of its own.
