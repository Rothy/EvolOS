# ADR 0034: Views stay, and their name opens them

- **Status:** Accepted
- **Date:** 2026-12-26
- **Builds on:** [ADR 0013](0013-one-list-of-actions.md), [ADR 0015](0015-save-on-the-stick.md), [ADR 0020](0020-views-by-the-model.md), [ADR 0026](0026-views-in-parts.md)

## Context

A view belonged to the message that built it. A new chat or a restart ended it, and nobody could find it again. A person wants to see all views at one place, with the ones they use at the front, and wants to open one by its name.

## Decision

**A view is kept when it is opened for the first time.** From then on it is on the stick and in a menu on the left, next to the cells on the right. **EvolOS** at the top left opens both. Each view is an icon with its name, because an icon is found faster than a line in a list, also with a finger. A view without an icon shows its first letters.

**What a person uses goes down from the top, and what sets up EvolOS stays at the bottom.** The chat is always first, because it is where a person begins. The tasks, the music and [upcycling](0068-upcycling.md) follow. Then come the [views of the rooms](0052-automation.md#the-view-builds-itself) that somebody keeps, and then the other views of the user. EvolOS Setup is at the bottom left with the devices and the automation next to it, and later pages for administration join them there. The places of what belongs to EvolOS never move, so a person finds them without looking.

**The order of the user's views is by use.** What was opened most often in the last 30 days comes first. With the same number, the last one opened wins. The interface does not explain this.

**The name is enough.** Whoever writes `Amazon` opens the view with this name, without a model. A part of the name is enough if only one view has it. A longer question goes to the model, which has the action `open_view`. It hears the names only with a question that can be about views, so they do not go to a model on another computer with every message. Opening needs no card, because it changes nothing.

**The small model on this PC learns `open_view` only together with the names.** In its fixed list, one more action made it take other orders for this one, such as a question about the network. Large models have the action in their list all the time.

**A view on the stick is a text.** The first line says the version, then come the name, the icon, the entry of the catalog, the openings of each day, an empty line and the description of the view. A version that EvolOS does not know keeps its place and is never overwritten.

**One file holds 32 places,** `VIEWS.DAT`, and each place has two halves that take turns, as in [ADR 0015](0015-save-on-the-stick.md). The storage cell does not know what is in a place, and the chat reads it like the words of a stranger: a view is checked again before it opens. If all places are taken, the view that is used least makes room.

**A new version replaces the old one.** A view that the model changes stays the same view. Two views that have nothing in common get different names, the second one with a number.

## Alternatives

- **One file for each view.** EvolOS cannot create files, only overwrite them.
- **Asking whether to keep a view.** One more question at each view, and a wrong answer loses it.
- **The order by name or by hand.** It is stable, but somebody has to care for it.
- **Views and cells in one list.** Cells are parts of the system and views belong to the user.

## Consequences

- `VIEWS.DAT` needs 4 MiB on the stick.
- What a person typed into a view is not kept after switching off. That is the next step, together with a button to remove a view.
- An entry of the published catalog can have an icon. An EvolOS from before this decision leaves such an entry out and keeps its own.
