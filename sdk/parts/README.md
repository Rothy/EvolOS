# Views in parts

A strong model builds a view from separate parts, with programs of its own. This crate knows the format. Why it exists: [ADR 0026](../../docs/adr/0026-views-in-parts.md). The small model on this PC writes the [other format](../views/README.md).

The [`examples/`](examples) are two real answers of a model, a board for tasks and a game, and a household budget that shows most of the elements. [`look`](../../views/made/README.md#look-at-it) draws them.

## The parts

Each part follows a line of its own. The same text goes from the model to EvolOS and back when the user wants a change.

```
=== view
{"title": "Shelves", "values": {"moves": 0}, "content": [{"text": "{moves} moves"}]}
=== element box
{"takes": ["name"], "size": [240, 44], "content": [{"rect": [0, 0, 240, 44]}]}
=== processes
// Begins again.
function again() { moves = 0; }
=== abilities
["time"]
```

| Part | How many | What it holds |
|---|---|---|
| `view` | one | What is seen, the values, and what happens when the user does something |
| `element NAME` | any | How one kind of thing looks. It knows only its parameters |
| `processes` | none or one | Functions and constants. The line of comment before a function says what it does |
| `abilities` | none or one | What the view uses from outside. Using one without naming it is a mistake |

The checker corrects slips whose meaning is clear: calculations without quotes, texts without their end, two elements in one object, and a missing `}`. Everything else becomes a problem with its part and line, for the model.

## The view

| Property | What it holds |
|---|---|
| `title` | The name of the view, without calculations |
| `icon` | One emoji for the menu with the views. Without it, the menu shows the first letters of the name |
| `values` | What the view remembers. Any JSON. The names are variables in all code |
| `start` | Statements that run once when the view opens |
| `every` | A list of `{"seconds", "if", "do"}`. Repeats while the condition holds |
| `keys` | Statements for `left right up down space enter escape backspace`, letters and digits |
| `content` | The elements from top to bottom |
| `width` | `"wide"` for a view that needs the whole window without a board |

A **text** can hold calculations in braces. A **calculation** is an expression in a string, or a number. **Statements** are code in a string. Both use [the language of `sdk/script`](../script/README.md).

## Elements

| Element | Other properties |
|---|---|
| `heading`, `text`, `note`, `big`, `badge` | |
| `alert` | `look`: `info`, `good`, `warning`, `error` |
| `facts` | An object of names and texts |
| `progress` | `max` |
| `divider` | |
| `button` | `do`, `look`: `normal`, `main`, `danger` |
| `input` | `label`, `lines`, `do` |
| `number`, `slider` | `label`, `min`, `max`, `step`, `do` |
| `checkbox`, `switch` | `label`, `do` |
| `choice` | `label`, `options`, `look`: `buttons`, `radio`, `menu`, `do` |
| `table` | `as`, `columns` |
| `chart` | `as`, `label`, `amount` |
| `row`, `column` | |
| `panel`, `section` | `content` |
| `tabs` | A list of `{"tab", "content"}` |
| `each` | `as`, `index`, `across`, `content` |
| `element` | `with` |
| `board` | `background`, `content`, `down`, `move`, `up` |

`columns` holds `{"Heading": TEXT}`, and a text knows the entry of its row. `{"name": "Heading"}` works too if the rows have that property.

The input of an element names the value that it changes, such as `task.done`. `do` runs after the change.

## Things on a board and in own elements

`x` and `y` begin at the upper left corner. Later things are above earlier ones. A board scales to the space that is left.

| Thing | Value |
|---|---|
| `rect` | x, y, width, height, with `round` |
| `circle`, `ellipse` | x, y, radius, or two radii |
| `line` | x1, y1, x2, y2 |
| `polygon` | x and y of each corner, or a calculation of such a list |
| `path` | The data of an SVG path |
| `text` | `at`, `size`, `align`, `bold`. y is the middle of the letters. With `width`, long lines break. With `lines`, at most so many are shown, and `…` ends the last one |
| `element` | `with`, `at` |
| `group` | `at`. Holds things |
| `each` | `as`, `index`, `content` |

All of them know `fill`, `stroke`, `thick`, `opacity`, `shadow` and `if`. On a board also:

| Property | What it does |
|---|---|
| `press` | Statements for a click |
| `drag` | What is dragged, any value. Nothing can be dragged if it is `null` or `false` |
| `with rest` | The later entries of the same `each` move along |
| `drop` | Statements for something that is dropped here. `dropped` is the value of `drag`. If they change nothing, the next possible place gets its chance, and at last the thing goes back |
| `key` | Names the thing. It glides to its new place when the values change |

An **own element** has `takes`, `size` and `content`.
