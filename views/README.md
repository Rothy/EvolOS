# Views

A view is what you see for a task. It arranges [elements](../elements), in the one style of the computer, and connects them to [abilities](../abilities).

[`chat`](chat) is the first view and the home of EvolOS. You can change it like every other part.

| You want to change | Place |
|---|---|
| Colors, font sizes and shared measures | [`elements/src/style.rs`](../elements/src/style.rs) |
| How text, a line or a button looks everywhere | [`elements/src/scene.rs`](../elements/src/scene.rs) |
| What the chat shows and where | [`chat/src/view.rs`](chat/src/view.rs) |
| What the chat does | [`chat/src/app.rs`](chat/src/app.rs) |

You can look at the result [without starting EvolOS](../docs/testing.md#use-it-by-hand).

## Rules

- A view uses the colors and font sizes of the style and never its own.
- If another view could use a part too, make it an element.
- A view never asks for rights and never imitates a message of the system.

The views here are programs. A language model can also describe a view in data, which everybody can share safely. The format is in [`sdk/views`](../sdk/views), and [`made`](made) does what such a view says when somebody uses it. EvolOS does not draw these views yet. Why: [ADR 0006](../docs/adr/0006-abilities-elements-views.md) and [ADR 0020](../docs/adr/0020-views-by-the-model.md).
