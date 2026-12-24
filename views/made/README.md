# Views that a model built

A model describes a view in data, in the format of [`sdk/views`](../../sdk/views). This crate shows such a view and does what it says. It is not a cell. The [chat](../chat) uses it and gives it a place on the screen.

```rust
let made = Made::new(check(&text)?, now, seed);
let mut screen = Screen::new(made);
let items = screen.view(&mut fonts, area);
```

| Part | What it does |
|---|---|
| [`Made`](src/lib.rs) | Holds the values. Takes an `Event`, and `tree` says what is to be seen now |
| [`entries.rs`](src/entries.rs), [`timer.rs`](src/timer.rs), [`slides.rs`](src/slides.rs) | The elements that bring their behavior along. They consist of the simpler parts of the tree |
| [`Screen`](src/screen.rs) | Draws the tree and turns the mouse, keys and typed text into events |
| [`draw.rs`](src/draw.rs) | Chooses an [element](../../elements/README.md) for each part of the tree |

## What always holds

- A view reaches nothing but its own values. It has no files, no network and no rights.
- Nothing is drawn or can be clicked outside of `area`, in any size.
- Each event and each look at the view has a limit of steps, so a view cannot stop the chat.
- A calculation without a result shows `-` instead of a number, and the view goes on.
- Time passes only while a view needs it. `needs_time` says so.

## Limits

- The values are gone when the view is closed. Saving them does not exist yet.
- A timer counts whole seconds. It goes on while something else is open, but not after the view is closed.
- The buttons of these elements, such as "Add" and "Start", are English in every view.
- The description chooses the elements and their order, but no colors, sizes or places.

## Look at it

The [preview of the chat](../../docs/testing.md#use-it-by-hand) shows [a view with every element](examples/every-element.json) in several sizes.
