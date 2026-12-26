# ADR 0020: The language model builds views

- **Status:** Accepted
- **Date:** 2026-12-24
- **Changed by:** [ADR 0026](0026-views-in-parts.md)

## Context

[ADR 0006](0006-abilities-elements-views.md) says that a view is data and that an AI can put it together. There was no format for it, too few elements, and nothing that shows such a view. We also asked whether to take Bootstrap for the elements.

## Decision

- **A set of elements of our own, with the idea of Bootstrap.** Bootstrap itself is CSS and JavaScript for a browser. EvolOS has no browser, and one would be larger than everything else here together. So we take the idea: buttons, fields, lists, tables, cards, alerts and so on are there from the start, look the same everywhere and work with the keyboard. They are Rust code in [`elements`](../../elements), without jQuery or any other script.
- **A view is a description in JSON.** It names elements, holds a few values, and says which value changes when a button is pressed. It has no loops, no functions and no way to load anything, so every step ends and its size has a limit.
- **Elements bring their behavior along.** Small models fail at programming, even when the parts are simple: at a form that adds a row, at time that passes, at going through rows. So a list with its form, a counter, a timer and slides are elements too. The model says what they are about and writes no statements for them. It names the elements it wants before it writes anything else about them, and then has to use them. We only add such an element if any library of components would have it.
- **Everything is checked before it is shown.** Unknown elements, values that do not exist, wrong types and descriptions that are too large are refused. The user reads why.
- **Mistakes of a finished view are corrected by fixed rules.** Parts that do nothing or work against themselves are taken out before the view opens. We do not forbid them while the model writes, because it would fill the gap with something else.
- **The model on this PC can only write what the format allows.** The checker looks at every word before the model writes it. So even a small model makes no mistakes in the form, only in the content.
- **A view has no rights.** It cannot reach files, the network, settings or other cells. It works with what the user enters, with the time, and with what is in its description.
- **A view never looks like the system.** It is drawn below the header of EvolOS, which says that it is a view the user asked for, and it cannot draw outside of its area.
- **The user has the last word on what they get.** Fixed rules guess from the words whether somebody wants a view, and they can be wrong. So "Answer instead" turns the last wish into an ordinary question, at any time.
- **No finished tools in disguise.** The instructions for the model explain the parts and never a certain tool. Otherwise we would test our own templates and not the idea.

## Consequences

- How good a view is depends on the model. We measure it with wishes that are kept apart from the instructions, and say which model manages what. For wishes that somebody had before, there are ready-made views, see [ADR 0022](0022-ready-made-views.md).
- What the parts cannot express cannot be built. A missing part is a proposal for the community and not a reason for code in a view.
- A view gets a cell of its own once the display knows more than one window.
