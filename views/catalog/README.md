# Catalog of ready-made views

Somebody built a good view, others checked it, and now everybody has it. The language model of the PC looks here first: it picks the view that fits the wish and fills in the details.

## Add a view

One view is one file in [`views`](views). You do not have to program, a view is only data. Its name is the file name, with small letters and `-`.

```json
{
  "about": "Splits the bill of a restaurant and the tip among people",
  "words": ["tip", "bill", "split", "Trinkgeld", "Rechnung"],
  "fill in": {
    "bill": "the bill without the tip",
    "people": "how many people share it"
  },
  "view": {
    "title": "Split the bill",
    "values": {"bill": 50, "people": 2},
    "content": []
  }
}
```

| Part | What it is for |
|---|---|
| `about` | One sentence that says what the view does. The model decides by it, so say what makes it different from similar ones |
| `words` | What people call it, in every language you know. The search uses them |
| `fill in` | The values that the model may set, and what they are. `"title"` lets it change the title too |
| `view` | The view in [the format for views](../../sdk/views/README.md) |

An entry has at most 32 KB, a sentence of 200 bytes, 40 search words and 12 fields. The view brings good values to start with, so it also works when nobody fills in anything. The limits of a number come from its element: an entry with `"min": 0` never gets a negative number. A list can be filled with up to 12 rows, and its first row names the fields.

Look at your view and check it:

```text
cargo run --example look -p evolos-catalog --target <your PC> -- <folder for the pictures> <file.json>...
cargo test -p evolos-catalog --lib --target <your PC>
```

[Test EvolOS locally](../../docs/testing.md) says what to write for `<your PC>`.

If the view calculates something, add an example with the right result to [`results.rs`](src/results.rs). Work the result out in another way, not with the view.

## Views shared from EvolOS

Whoever lets EvolOS build a view can share it right there. It arrives as an issue, and a [workflow](../../.github/workflows/shared.yml) turns it into a pull request with that person as the author of the commit. Its `about` and `words` only repeat the title, and `fill in` is empty, so a maintainer completes them. The checks fail as long as the search does not find the view first by its words.

## Withdraw a view

A deleted file stays on every PC whose EvolOS brought it along. To take a view away everywhere, replace what is in the file with `null`.

## What makes a good entry

- It does one thing, and what it does is right. Say where a formula or a number comes from in the pull request.
- It looks good in a small window too.
- It is useful to many people. A view that only differs in its values from another one is better a value of that one.
- No names, brands or data of real people.

A view reaches nothing but its own values, so it cannot do harm. It can still be wrong, and that is why people check it.
