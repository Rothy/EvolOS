# Views that a model built

This cell shows a view that a model built, and does what the view says. Each open view has one of its own, without rights. The [chat](../chat) starts it, gives it the description, a size and the input, and shows the picture that comes back. If it crashes or hangs, only this view ends: [ADR 0036](../../docs/adr/0036-web-pages-as-views.md).

The chat also uses the crate itself, to check and try a view before anybody sees it.

There are two formats. The small model on this PC describes a view in the data of [`sdk/views`](../../sdk/views), and strong models build [views in parts](../../sdk/parts) with programs of their own. A `Screen` shows both.

```rust
let mut screen = Screen::new(Made::new(evolos_views::check(&text)?, now, seed));
let mut screen = Screen::parts(Live::new(evolos_view_parts::check(&parts)?, now, seed));
let items = screen.view(&mut fonts, area);
```

| Part | What it does |
|---|---|
| [`Guest`](src/guest.rs) | Answers the messages of the chat in the cell: what it shows, in a picture and in words, and what it did |
| [`Made`](src/lib.rs) | Holds the values of a described view. Takes an `Event`, and `tree` says what is to be seen now |
| [`Live`](src/live.rs) | The same for a view in parts. It runs the programs in a `Machine` of [`sdk/script`](../../sdk/script) |
| [`board.rs`](src/board.rs), [`hand.rs`](src/hand.rs) | What stands on a board, and what the user drags on it |
| [`entries.rs`](src/entries.rs), [`timer.rs`](src/timer.rs), [`slides.rs`](src/slides.rs) | The elements that bring their behavior along. They consist of the simpler parts of the tree |
| [`Screen`](src/screen.rs) | Draws the tree and turns the mouse, keys and typed text into events |
| [`draw.rs`](src/draw.rs) | Chooses an [element](../../elements/README.md) for each part of the tree |

## Views in parts

- `Live::trial` uses a view once before anybody sees it: it presses, drags, types and waits for answers. An event may only take half of its steps there, because later there is often more to calculate. It also names symbols that no font has. Its problems name the part and the line, so that the model can correct them.
- Call `tick` before every event and again when `rest` is over. `rest` is `0.0` while something moves.
- If a program fails, the values are as before the event, and `problem` says why. The view goes on.
- `change` gives an open view new parts. Its values stay, except the ones whose first value is another one now.
- `draw_element` draws one element of its own as it stands in the view.

The programs run again only after a change, not while something is dragged. A board scales to the space that is left. If it gets larger that way, the other elements stand beside it.

### Things on a board

After 6 pixels, a press becomes a drag. A dropped thing goes to the place it covers most. If nothing changes there, the next one gets its chance, and at last the thing glides back. Tab reaches everything that can be pressed or dragged. Enter picks a thing up, Tab chooses between the places that take it, Enter drops it, and Escape lays it back. Space always presses.

The view can have keys of its own. The first of these that knows a key gets it:

1. An open menu, or what the user carries with the keys.
2. Tab, always.
3. The field in which the user writes. Escape goes on to the view, and so does Enter in a single line.
4. The control or the thing with the focus, for Enter and Space, and the arrows of a slider.
5. The view.
6. The arrows, which move the focus or scroll.

So that its keys work at once, a view in parts begins without a focus, unless it begins with a field.

## What always holds

- A view reaches nothing but its own values. It has no files, no network and no rights.
- Nothing is drawn or can be clicked outside of `area`, in any size.
- Each event and each look at the view has a limit of steps, so a view stays usable while it calculates.
- The drawing of a view has a limit too, by the pixels and edges it covers. What exceeds it is left out, and the view says so.
- In a described view, a calculation without a result shows `-` instead of a number, and the view goes on.
- Time passes only while a view needs it. `needs_time` says so.

## Limits

- The values are gone when the view is closed or its cell ends. Saving them does not exist yet.
- A timer counts whole seconds. It goes on while something else is open, but not after the view is closed.
- In a view in parts, an event may take 5 million steps, drawing 1 million, and all values together 6 MiB.
- After an event that failed, variables that only a function still holds keep their new values.
- Reading the programs needs up to 128 KiB of the stack. A cell has 256 KiB, so call `check` and `Live::new` from a shallow place and not while drawing.
- In a described view, the buttons of elements such as the timer are English, and there are no colors, sizes or places to choose. Views in parts have them on boards and in own elements.

## Look at it

The [preview of the chat](../../docs/testing.md#use-it-by-hand) shows [a view with every element](examples/every-element.json) in several sizes.

[`look`](examples/look/main.rs) opens a file with parts, uses the view and writes pictures of it. It also tells what is wrong in the parts and how long a picture takes:

```
cargo run --release --example look -p evolos-made --target x86_64-pc-windows-gnu -- dist sdk/parts/examples/solitaire.txt press:445,118 picture:drawn measure
```
