# Descriptions of views

A language model builds a view by describing it in JSON. This crate knows the format. Why it exists: [ADR 0020](../../docs/adr/0020-views-by-the-model.md).

```json
{
  "title": "Example",
  "icon": "🧮",
  "values": {"x": 1, "on": false, "rows": [{"name": "a", "size": 2}]},
  "computed": {"total": "sum(rows, item.size) * x"},
  "content": [
    {"number": "x", "label": "Factor", "min": 0},
    {"list": "rows", "content": [{"text": "{item.name}: {item.size}"}]},
    {"button": "Add", "do": "rows.push({name: 'b', size: x})"},
    {"big": "{round(total, 2)}"},
    {"switch": "on", "label": "Count up"}
  ],
  "every second": "if (on) { x = x + 1 }"
}
```

| Part | What it holds |
|---|---|
| `title` | The name of the view |
| `icon` | One symbol for the menu with the views. Without it, the menu shows the first letters of the name. Small models are not asked for it |
| `plan` | How the view works, in the words of the model. Nobody sees it, but small models calculate better after writing it. The checker does not need it |
| `blocks` | The elements that do the work of the view, chosen by the model before it writes values. Small models pick from a list better than they program, and the `Guide` holds them to their choice. The checker does not need it |
| `values` | What the view remembers, with start values: numbers, texts, yes or no, and lists. The first row of a list names its fields. If the first row is blank, the list starts empty |
| `computed` | Results that are always up to date. Optional |
| `content` | The elements from top to bottom |
| `every second` | Statements for each second. Optional |

[`src/format.rs`](src/format.rs) lists every element, property, function and limit. The checkers, the schema and the tests of the instructions all read these tables, so a new element starts there.

- **Texts** can hold calculations in braces.
- **Calculations** know `+ - * / %`, `^` for powers, comparisons, `&& || !`, `a ? b : c`, functions and the fields of lists. In a list, `item` is the row.
- **Statements** change a value, change a list, or do so under a condition. There are no loops, so every step ends.
- **`if`** shows an element only under a condition. For a list, a table and a chart, it chooses the rows.

## Elements that work alone

Some elements bring their behavior along. They need no statements, so a small model only has to choose them.

| Element | What it does alone |
|---|---|
| `entries` | The fields of the first row become a form that adds rows. Rows can be checked, corrected and removed |
| `counter` | A number with minus and plus, also for a field of a row |
| `timer` | Start, pause and reset. The `mode` `up` counts up and can keep `laps`, `down` begins with `seconds`, and `phases` goes through several lengths with names in turn. Calculations can read its value |
| `slides` | One row after the other, with a `back` that stays hidden until somebody wants to see it |

## What the crate offers

| Name | What it does |
|---|---|
| `check` | Reads a complete description. Says in one sentence for the user and one for the model what is wrong |
| `tidy` | Corrects a complete description before it opens |
| `Guide` | Looks at each piece of text while a model writes, and only lets through what can become a valid description. `close` completes it when the room gets short |
| `begun` | Reads the title and counts the elements of a description that a model still writes |
| `INSTRUCTIONS` | Explains the format to a model |
| `about_open_view` | Comes before a wish that changes an open view |
| `schema` | The format as JSON schema, for models on other computers |
| `Ready` | A ready-made view of the [catalog](../../views/catalog/README.md), and what can be filled in |
| `Offers`, `Form`, `Choice` | A few ready-made views to choose from: the question for the model, the guide for its answer, and the answer itself |

The `Guide` also refuses what can never do anything: a progress bar with a fixed number, an alert without a condition, and a statement like `x = x`.

What only shows in the finished description, `tidy` corrects: it takes out numbers and choices that nothing uses next to fields that matter, buttons without an effect, and conditions with which a field would hide itself, and it gives every timer its own value. The program keeps the tidied description and changes start from it.

A schema cannot look into calculations and does not know names. That is why an answer from another computer always goes through `check`.

What happens when somebody uses the view: [`views/made`](../../views/made).

## Try a wish

With the model in `models/`, on the host:

```
cargo run --release --example view -p evolos-model --target x86_64-pc-windows-gnu -- "WISH"
```

It prints the description, whether it is valid, the tokens and the time. A second text that begins with `+` changes the view before it. The environment variable `MODEL` names another model file.

To see which ready-made views the model chooses, write some wishes into a file, such as `[{"wish": "split a bill"}]`:

```
cargo run --release --example choose -p evolos-model --target x86_64-pc-windows-gnu -- WISHES.json
```
