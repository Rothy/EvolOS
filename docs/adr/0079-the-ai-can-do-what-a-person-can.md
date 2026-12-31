# ADR 0079: The AI can do what a person can

- **Status:** Accepted
- **Date:** 2026-12-31
- **Builds on:** [ADR 0013](0013-one-list-of-actions.md), [ADR 0023](0023-handbook-for-the-ai.md), [ADR 0039](0039-a-line-in-every-view.md), [ADR 0046](0046-desired-and-reported.md)

## Context

[ADR 0013](0013-one-list-of-actions.md) says that a button, a written command and the model lead to the same action. On 2026-12-31, this was true for a small part: the views had 227 kinds of buttons and similar inputs, and the model knew 21 actions. Many of the 227 only change the picture. But nobody could ask the AI to turn the sound down or to install an update.

Nothing noticed the gap. A new button worked without the AI, so each new function made it larger. What the model read about EvolOS was partly written by hand and no longer true.

The maintainer decided on 2026-12-31 that the AI can do the same as every view, every setting and every button, also as EvolOS grows, and that all of EvolOS is changed step by step.

## Decision

**A view has no abilities of its own.** It shows what is and says what a person wants. The AI says it in the same way, and the same code carries it out.

**Most of it is a value, not a command.** A setting such as the volume has a name, allowed values, the present value and the one before. The AI needs two abilities for all settings: read and set. So it can use a new setting on the day it is built. Only real deeds, such as a restart or an update, stay actions of their own.

**The value belongs to whoever may keep it, never to a view.** This is not always the cell that carries it out: `sound` hears everything and so must not reach the storage ([ADR 0074](0074-sound.md)). For now, the settings are together in the cell `chat`, apart from the views in it.

**The compiler asks for each button how the AI gets there.** Every kind of button names one answer: a setting, an action, only the picture, only for a person, or missing. Without an answer, EvolOS does not build. A test counts what is missing, and this number may only get smaller.

**Only a person** types a passphrase, answers a question of the system, compares digits and gives others rights. These buttons say so.

**What the AI may do depends on the effect,** and the system decides about that, not whoever offers an action. A driver, a device or a program from outside cannot call itself harmless.

| Effect | What happens |
|---|---|
| Reads | At once. Private values go to a model on another computer only after a yes |
| Can be taken back | At once if the person wrote about it or a strong model chose it, with a way back. Otherwise a card |
| Everything else | Always a card |

**A strong model searches, a small one is led.** The list gets too long to read for every question.

- A strong model gets a search over all settings and actions, and can do several steps with the result of each one.
- The small model on this PC reads about 20 tokens in a second. It goes through a tree: first the area, such as *Sound*, then what there, then the value. Each question has a few short words to choose from, and always *none of these*. The maintainer suggested this. Mistakes add up over the levels, so the way back counts as much as the way down.
- Whether the tree is good enough is measured with sentences that nobody used to build it, against the fixed list of today. Until then, the small model keeps a short fixed list.

**What a model reads about EvolOS is made from these lists,** and not written a second time.

## Alternatives

- **Every message between cells becomes an action.** The volume shows why not: the message to `sound` changes it, but does not save it.
- **The model presses the buttons on the screen.** It works everywhere at once and is how a strong model uses [views it built](0039-a-line-in-every-view.md). But a button says little about its effect, so nobody could decide what needs a question.
- **Search by words for the small model.** A first version offered an action only if fixed words fitted, and failed at "Keyboard umschalten".
- **A server for the Model Context Protocol inside.** Cells already have safe channels. The lists have its form, so a bridge to the outside stays possible.

## Order

1. Every button names its way. The sound becomes the first setting with one value for Setup, the music, a sentence and the AI.
2. Measure the tree with the small model.
3. Updates and Wi-Fi, then one view after the other, until nothing is missing.
4. Several steps for strong models.
5. Devices, drivers, views somebody built and programs outside bring their own.

## Consequences

- Whoever builds a button thinks of the AI once, when the compiler asks.
- A test shows how far we are.
- For a while, there are two forms next to each other: settings, and the older actions such as `set_keyboard`.
