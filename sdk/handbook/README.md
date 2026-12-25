# Handbook

What the AI knows about EvolOS. A model cannot know EvolOS by itself, so a question brings the one to three topics that fit it, and the AI answers from them. Most questions are about something else and bring none.

**If your change alters what a person can do, see or write, change the topic too, in the same commit.** Otherwise the AI tells people something wrong.

## Write a topic

One topic is one file in [`topics`](topics). A new file is enough, nothing else has to know it.

```markdown
# Keyboard layout

> Search: keyboard layout, wrong keyboard, tastatur, "exact words"
>
> Covers: Keyboard, set_keyboard

To change it, select **Keyboard** in Setup or write `Switch the keyboard to US`.
```

| Part | What it is for |
|---|---|
| `Search` | Terms with a comma between them, in every language you know. A question has to contain all words of a term. In quotes, they have to stand next to each other. A question about "EvolOS" or "this PC" needs only some of the words |
| `Covers` | The [sections of Setup](../../views/setup/src/lib.rs) and the [actions](../actions/src/lib.rs) that it explains. Leave it out if there are none |
| Text | One paragraph of at most 500 characters, because a small model reads slowly. Short sentences, only what works today, and what to do instead if something does not |
| `**bold**` | A label, exactly as on the screen |
| `` `code` `` | What a person can write in the chat |

A term that is too general gives the AI a topic for questions about the world. "keyboard" alone would be found by "Who invented the keyboard?".

## What the tests check

- Every section of Setup and every action has a topic.
- Every label is on the screen, and everything to write in the chat works.
- Common questions find their topic, and questions about the world find none. Add yours to [`tests.rs`](src/tests.rs).
- The real model answers a few questions from the handbook, if it is in `models`.

Nothing can check whether a sentence is still true. That is up to you.

Why: [ADR 0023](../../docs/adr/0023-handbook-for-the-ai.md).
