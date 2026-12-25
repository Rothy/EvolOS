# ADR 0022: A catalog of ready-made views

- **Status:** Accepted
- **Date:** 2026-12-25

## Context

A strong model builds almost every view that somebody wishes for ([ADR 0020](0020-views-by-the-model.md)). The small one on the stick makes no mistakes in the form, but the result is useful for only a few of the wishes. Most wishes are not new, though: somebody else already wanted to split a bill or to convert miles. Our [plan](../plan.md#47-abilities-and-views-instead-of-apps) says that EvolOS searches for what fits and builds only what is missing.

## Decision

- **[`views/catalog`](../../views/catalog) holds ready-made views from the community.** One file is one view with a sentence about it, search words in any language, and the values that may be filled in. Adding one is a pull request, and nobody has to program for it.
- **Fixed rules search, the small model chooses and fills in.** A search for words finds up to four views. The model takes one of them, or none, and fills in what the wish says. It sees the names first and the fields of the chosen one afterwards, because it got more right that way in our measurements.
- **A choice cannot break anything.** The model can only write the name of a view it was offered and values of the right kind. What the wish does not say keeps its default.
- **"None" is a good answer.** Then the chat says that nothing is ready for this wish, and the user decides: build it anyway, use a stronger model, or get an ordinary answer. A tool that is only similar would be worse.
- **Strong models build freely.** They do not see the catalog. Fixed rules decide by the size of the model who chooses and who builds, and "Build it anyway" always works.
- **The user sees what they got.** A view from the catalog says that it is ready-made.
- **EvolOS brings a copy and fetches the newer one from GitHub,** only for a wish and once after each start. If that fails, the next wish tries again. It fetches the whole catalog, so nobody learns what the wish was. Without a network the copy is enough.
- **An entry that turned out to be wrong can be withdrawn,** also from the copies on the sticks.
- **The file on GitHub never changes its format.** A new format gets a new file next to it, so older versions of EvolOS keep theirs.
- **What the user typed survives a change.** If a value does not fit into the limits of the view, EvolOS takes the nearest one that does and says so.
- **Entries that this version cannot show are left out.** Everything from the internet goes through the same checks as a view that a model wrote.

## Relation to "no finished tools in disguise"

ADR 0020 forbids to hide finished tools in the instructions for the model, because we would then test our templates and not the idea. This still holds. The catalog is not hidden: the view says so, its entries are files that everybody can read, and we measure free building and choosing separately.

## Consequences

- With the small model, EvolOS reliably does what is in the catalog, and it grows with everybody who adds a view.
- Until the catalog is signed as in [ADR 0017](0017-drivers-from-the-internet.md), whoever controls our repository controls it. A view has no rights, which limits the damage to wrong results.
- The search compares words and does not understand them. An entry is only found through words that somebody wrote down.
- Views cannot use abilities yet. That is the next step for the format.
