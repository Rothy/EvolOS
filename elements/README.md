# Elements

Elements are the ready parts of a view, in the one style of the computer. They are drawn directly as pictures, without HTML or a browser.

An element is a function of [`Scene`](src/scene.rs). It gets a place, its content and an action of your view, draws itself and returns its height. It remembers nothing: whatever is on, chosen or open comes from the view each time.

```rust
let mut scene = Scene::new(&mut fonts, screen);
(scene.focus, scene.hover) = (focus, hover);
scene.fill(screen, 0, GROUND);
scene.scroll(screen, 720, &mut scroll, |scene, at| {
    let mut flow = Flow::new(at);
    flow.add(|at| scene.heading(at, 1, "Title"));
    flow.near(|at| scene.body(at, "What this page is for."));
    flow.apart(|at| scene.switch(at, "Do it", is_on, Some(Action::Toggle)));
    flow.height()
});
let Drawn { items, hits, stops } = scene.finish();
```

## Arrange

| You want | Use |
|---|---|
| Elements below each other | `Flow`: `add` for the usual gap, `near` for what belongs together, `apart` for a new part |
| Elements next to each other | `Row` with a weight for each column. Without enough width, they move below each other |
| More than fits | `scene.scroll` with a `Scroll` that the view keeps |

## Choose an element

| Element | When to use it |
|---|---|
| `heading`, `body`, `note` | Titles in three levels, text, and text that matters less |
| `facts` | Names with their values |
| `badge`, `badges` | One or two words about a state, or several next to each other |
| `alert` | Something the user should know now, next to what it is about |
| `toast` | A short message that something is done. The view removes it |
| `dialog` | A question that has to be answered first. Draw it last |
| `empty` | Nothing is there yet. Offers a way on |
| `progress` | How much of a known amount is done |
| `chart` | Compares a few numbers as bars |
| `clock` | Large text such as the time, directly on the background |
| `button`, `buttons` | Does something. Only one `Strong` on a page, `Danger` for what cannot be undone |
| `field`, `long_field` | Text on one line or on several |
| `number` | An exact number |
| `slider` | A number chosen by feel |
| `counter` | A number changed in steps, with minus and plus |
| `switch` | On or off, at once |
| `checkbox` | On or off, together with a button that follows |
| `segments` | One of two to four with short names |
| `radio` | One of up to about six |
| `select` | One of many. Opens a list and finds a choice by its first letters |
| `list` | Things to open or choose, each with a detail, a badge or a button |
| `table` | Several values of many things, to compare them |
| `tabs` | Parts of a page of which only one is needed at a time |
| `section` | Details that most people do not need |
| `card` | Holds together what belongs together, never inside another card |
| `divider` | Separates parts when a gap is not enough |
| `icon` | A simple drawing from [`Icon`](src/icon.rs) |

## Draw freely

A board, a card or a chart of your own needs no element. `scene.draw` takes a `Shape`, cuts it to the visible part and draws it above what came before.

| Shape | What it is |
|---|---|
| `Path` | An [`Outline`](src/outline.rs) with a color inside, a line on its edge or both |
| `Shadow` | What a box throws on the ground. Draw it before the box |
| `Box`, `Line`, `Text`, `Icon` | What the elements are made of |

- An `Outline` is a box with round corners, a circle, an ellipse, a line, a polygon or the data of an SVG path. `scaled` and `moved` change it, `contains` tells whether a point is inside.
- `Fonts::line` places text to the left, in the middle or to the right of a point. With `Fonts::below_middle`, the point is the middle of the letters.
- The highest byte of a color is its transparency. `faded` makes a whole shape weaker.
- Text and shadows are on whole pixels. Move things that belong together by whole pixels, or they shake against each other.
- `scene.hit` makes an area usable, and `hit_at` finds the uppermost one at a point.

## Keyboard and mouse

- `hits` are the areas that can be used now, in order. If several contain the pointer, the last one counts.
- `stops` also contain what is scrolled away. `next_stop` finds the next one for the Tab key, and `Scroll::show` brings it into view.
- An action belongs to one element only. An element without an action is shown as disabled.
- `Editor`, `Limits` and `Menu` take an `Edit`. The view decides which key means which `Edit`, so elements know no keyboard layout. `Editor::secret` shows dots instead of what is typed.

## Add an element

1. Try to build it from existing ones first.
2. Take every color, font size and shared measure from [`style.rs`](src/style.rs). Text needs a contrast of at least 4.5 to 1, and a test there measures it.
3. Return exactly the height that was drawn. Without content, return 0.
4. Accept everything: no text, very long text, no width, numbers that are not numbers. Skip what is not visible.
5. Use `active` or `button` for whatever can be used, so that the focus and the pointer look the same everywhere.
6. Add it to the table in [`tests.rs`](src/tests.rs), which checks these rules, and to the [gallery](examples/gallery.rs). Look at the pictures, also enlarged.

## Letters and symbols

Text can contain about 1,500 symbols and emojis: cards, chess, dice, arrows, stars, math, lines for boxes and more. They have one color. Where the color says what is meant, as with 🔴 and 💚, [`emoji.rs`](src/emoji.rs) knows it. All others take the color of the text. [`symbols.py`](assets/symbols.py) lists them, says where they come from and builds `Symbols.ttf`. Only the letters that are needed are read from it. Emojis that are not in it take no place, `font::missing` names them, and skin tones are ignored.

Greek letters exist without accents, for formulas. There are no Cyrillic or Vietnamese letters yet. They appear as boxes.
