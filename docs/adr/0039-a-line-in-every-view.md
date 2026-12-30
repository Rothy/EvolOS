# ADR 0039: A line to the model in every view

- **Status:** Accepted
- **Date:** 2026-12-27
- **Builds on:** [ADR 0020](0020-views-by-the-model.md), [ADR 0026](0026-views-in-parts.md), [ADR 0034](0034-views-that-stay.md)

## Context

Whoever opened a view left the conversation. To ask something about it, they went back to the chat, and the model did not know what they had seen. EvolOS is AI-centric, so the model should be within reach everywhere and know what the person is looking at.

## Decision

**Every view has one line to the model, at the bottom.** It is always one line high and always in the same place, where the text field of the chat is too. The view gets the room above it and never lies below it. New views have the line without doing anything for it.

**The line opens to the conversation.** From 1200 points of width on, it is a column on the right, so view and conversation are visible together. On smaller screens it opens upwards over the lower half.

**The line is missing only on purpose:** in the chat, which is the conversation itself, during the first setup, which leads through a few steps, and in full screen. *Full screen* and F11 are for views that a model built. A new exception belongs into `has_line` with its reason.

**With a question in the line, the model reads the open view.** It gets the text that the view shows, never a password, marked as content and not as an instruction. The model on this PC reads up to 800 letters, and only when they changed, because it reads slowly. Others read up to 3000. The text below the field says when they go to another computer.

**A large model can use and change a view that a model built.** It names an element by what is written on it, and EvolOS does what a press or an input would do. It stops at the first step that does not work and tells the person what happened. There is no question before, because such a view has no rights: nothing leaves it, and nothing outside changes.

**The model on this PC only reads.** It calls abilities wrongly too often. EvolOS recognizes a clear wish such as "make the button bigger" by itself, so views can still be changed.

**The line gives no way to another computer.** The view with [the screen of another computer](0073-operate-another-evolos.md) has the line like every view. But the model reads only that it is such a screen, never what is on it, and no wish in the line reaches that computer.

**In the views of EvolOS itself, nothing new is possible.** There the model has the same abilities as in the chat, with the same questions to the person.

## Alternatives

- **A line at the top.** It would be next to the title and buttons of the view, far from the text field of the chat, and a conversation that opens downwards would cover the start of the view.
- **A button that floats above the view.** It covers something in every view and needs one more press.
- **A picture of the view for the model.** The model on this PC cannot see, and text costs far less.
- **The description of the view instead of its text.** It is longer and does not say what the person sees now.

## Consequences

- Views get 56 points less height.
- A picture without text, such as a game board, tells the model little.
- What a view shows can try to give the model orders. It can do no more than the person allows in the chat, and in a view without rights there is nothing to gain.
- Each view hands over its text and takes the steps through [messages](0036-web-pages-as-views.md), because it runs in a cell of its own.
