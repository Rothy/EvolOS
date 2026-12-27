# ADR 0045: Texts that can be translated, and the model that made a part

- **Status:** Accepted, not built yet
- **Date:** 2026-12-27
- **Changes:** [ADR 0024](0024-sharing.md), [ADR 0026](0026-views-in-parts.md)

## Context

Every text for users stands in the middle of the code or of a view. People who build with EvolOS write in their own language, so the first shared game arrived with German buttons. Nobody can translate it without searching the code, and a model that gets only the word "Draw" cannot know whether a card or a picture is meant.

A shared part also does not say which model built it. That is a first hint at its quality, and it helps later: if a model turns out to make a certain mistake, we can find everything it made.

## Decision

**What is saved in the repository is in English.** Translations stand beside it, and search words may be in any language.

**Texts for users are in a file of their own, and each has a context.** One line is one text:

```json
{
  "new_game": {"text": "New game", "context": "Button. Ends the running round and deals new cards. At most 12 letters."},
  "moves": {"text": "Moves: {count}", "context": "Counter above the board. {count} is a number from 0."}
}
```

- The context says where the text stands, what it does or means, what each placeholder is and how long it may be.
- A sentence is one text. It is never put together from pieces, because other languages have another order.
- The file is `texts.json`, beside the code or the view. A translation is `texts/de.json` with the same names. Each line there also keeps the English text it was made from, so a program finds what is out of date.
- If a translation is missing, the English text appears.
- A model translates from the text and its context. A program checks that all names and placeholders are there.

**At home everything stays in the language of the person.** Only when the person shares, a model translates the texts into English. The person sees the English version before anything is sent, and the original goes along as a translation.

**A part says which model made it.** EvolOS writes the exact name of the model, its provider and the date into the part, not the model itself. If a second model changes it, both are listed, and so is a change by a person. The person sees this before sharing. It stays with the part in the catalog.

This is a hint and not a proof: whoever shares can change it. A good name replaces no check.

## Open questions

1. How do we write plurals? "Moves: 1" avoids the question, but not everywhere.
2. The name of a model at home can reveal something private. Is a general name such as "a model at home" enough then?
3. Which existing texts move first? The views of the catalog are the smallest step.

## Consequences

- The format for parts, sharing, the workflow for shared parts and the checks have to learn both.
- An entry gets larger, because every text brings its context.
- The model that builds a view has to write the contexts. The small model on this PC may be too weak for that.
