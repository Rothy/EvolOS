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
- The small model on this PC reads about 20 tokens in a second. It goes through a tree: first the area, such as *Sound*, then what there, then the value. Each question has a few short words to choose from, with examples. The maintainer suggested this. After the first and after the last question it is asked whether the user means exactly this, such as "plays the next song". Only two times yes counts.
- The fixed list of today comes first, and the tree follows if it finds nothing. They understand different sentences, and what works today stays.
- It stays a guess, so what comes from the tree needs a card, unless it only shows something or can be taken back and the person wrote about it.

**What a model reads about EvolOS is made from these lists,** and not written a second time.

## What was measured

With Qwen3 1.7B on 2026-12-31, 40 entries in 12 areas, and sentences in German and English. The questions were improved with the first 60 sentences. The other 60 were written before anybody saw a result for them and measured once. In each set, 42 are orders and 18 are not.

| Right | First 60 | | Unseen 60 | |
|---|---|---|---|---|
| | Orders | No orders | Orders | No orders |
| Fixed list of today, 11 actions | 7 | 18 | 5 | 18 |
| Tree | 25 | 18 | 18 | 17 |

- **One long list of the 40 entries is no way.** It found 12 orders and was often far off. "Do my speakers work?" became leaving the Wi-Fi.
- **"Is this an order?" is too general** for the small model. As an answer among the areas or as a question of its own, it took up to 10 of the 18 for orders. The concrete question afterwards takes 1.
- **The area is mostly right, the check is too strict.** "Please boot again" fails there.
- **Two more actions in the fixed list switched all of them off,** because its place was full. A test now finds this without the model.

Later on the same day, EvolOS had more actions, and list and tree worked together as they are built in. The unseen 60 again:

| | Orders right | Missed | Wrong | No orders right | Each order | Each other text |
|---|---|---|---|---|---|---|
| List alone | 9 | 30 | 3 | 18 | 21 tokens | 4.8 s |
| List, then tree | 21 | 12 | 9 | 18 | 132 tokens, 13.5 s | 52 tokens, 4.6 s |

- **The set was no longer fully unseen.** A text that begins like a question for a reason or a wish for a text, such as "Why" or "Write", skips the tree. This rule came after one false alarm in this set.
- **The seconds are rough,** because the PC built other things at the same time.
- **The tree took questions for orders** in another test with 89 texts, many of them about the network. Only 78 were right, and 90 % are needed. Now a question whose facts EvolOS already knows skips the tree, and the time zone changes only if the text is about a clock or a zone. That gave 84, with 5 wrong calls and none that needs a card every time. The 60 sentences were not measured again after this change.

**A strong model looks things up only if it is told when.** With Mistral Medium on 2027-01-01 and a few sentences, "Connect to the Wi-Fi Harbour" only opened the page of the network, because the lookup was for "what no other function does". Of four sentences with a name, one led to the lookup. Now the text says to call it first when the user names something. Then three of four did, and "the page of the balcony light" still opens the list of devices. Four other sentences were right. Three of these eight had led to the new text, so this is a first sign and no measurement. The text was shortened once more after that. In a second try on 2027-01-01, six sentences about other subjects, among them stopping the download of a model and leaving the unit, led to the right function in four cases, and a question got an answer in words. "I want to rename the balcony light" only got an explanation, until the list of subjects said "rename". After that, it and a similar sentence opened the dialog. A third try showed how much these few words matter: with "stop" instead of "stop loading" for AI models, "Stop loading the model" stopped the update of EvolOS. With the old words, it was right again.

**What only a few people need is looked up as well.** The jobs of a unit of computers, such as leaving or ending it, have no name that somebody chose, but every question would pay for their descriptions. So they are a subject of their own. A person who writes them needs no model.

**A call can say what the dialog should have.** Who asks to call the balcony light "Terrace" does not want to type it again. So a strong model gives the new name, the tags, the pin, the output of another device, the group or the Wi-Fi with its call. It stands in the dialog, and a person agrees or changes it. If it does not fit, the dialog opens as if nobody had said it. Whether a switch can do harm, only a person says. This needs no further request, so it comes before steps in which the model sees each result. In a try with Mistral Medium on 2027-01-01, three sentences with such a text brought it along, and one without left it out.

The measurement can be repeated: [`tree_tests.rs`](../../services/model/src/engine/tree_tests.rs). Most messages are no orders and end after the first check.

## Alternatives

- **Every message between cells becomes an action.** The volume shows why not: the message to `sound` changes it, but does not save it.
- **The model presses the buttons on the screen.** It works everywhere at once and is how a strong model uses [views it built](0039-a-line-in-every-view.md). But a button says little about its effect, so nobody could decide what needs a question.
- **Search by words for the small model.** A first version offered an action only if fixed words fitted, and failed at "Keyboard umschalten".
- **A server for the Model Context Protocol inside.** Cells already have safe channels. The lists have its form, so a bridge to the outside stays possible.

## Order

1. Every button names its way. The sound becomes the first setting with one value for Setup, the music, a sentence and the AI.
2. Measure the tree with the small model, and build it in. Done, see above.
3. Pages, music, updates and leaving the Wi-Fi. Done. Then one view after the other, until nothing is missing. What has a name, such as a song or an AI model, is chosen with one action for all of them, and the view that lists it finds the right one. So far only strong models know this action.
4. The search for strong models. Done for everything that is chosen by its name: the model reads only subjects such as music or drivers, and asks for the functions of one. This takes a second request, but keeps each other question short. Then several steps, where the model sees the result of each one.
5. Devices, drivers, views somebody built and programs outside bring their own.

## Consequences

- Whoever builds a button thinks of the AI once, when the compiler asks.
- A test shows how far we are.
- For a while, there are two forms next to each other: settings, and the older actions such as `set_keyboard`.
