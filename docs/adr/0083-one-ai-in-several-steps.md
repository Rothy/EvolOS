# ADR 0083: One AI takes several steps and knows your names for things

- **Status:** Accepted. The maintainer decided on 2027-01-02 what is marked below. The rest is proposed. Only [second names for devices and the mark for foreign text](#order) are built
- **Date:** 2027-01-02
- **Builds on:** [ADR 0039](0039-a-line-in-every-view.md), [ADR 0079](0079-the-ai-can-do-what-a-person-can.md)

## Context

There is one AI with one conversation, and every view has a line to it. Two limits show since [ADR 0079](0079-the-ai-can-do-what-a-person-can.md) gives it more abilities:

- **It does one thing for each message and does not see what came of it.** "Turn off the light in the hall and open the page of the kitchen" ends after the light. If a name fits nothing, the person reads why, and the model does not.
- **It does not know what people call their things.** Who says "outside" and means the balcony has to say "balcony" each time.

The maintainer asked on 2027-01-01 whether the chat should be the main system and each view something like a subagent with a memory of its own. A first draft gave the work to areas, such as *Devices* or *Music*, each with its own functions, steps and notes. A review advised against it: an area costs at least two more requests, loses what was said before, and its only clear gain, the notes, needs no model at all.

## Decision

**Decided by the maintainer on 2027-01-02:** one AI takes several steps and sees each result, and things have second names. About 40 sentences measure it. An area of its own is tried only if that fails.

Everything below is how we propose to build it.

### Several steps

**A strong model goes on until it is done.** It calls a function, EvolOS carries it out and answers with the result, and the model calls the next one or writes its answer. The person sees each step as a short line while it happens, and can stop.

**The steps belong to the message.** When the answer is there, the model forgets the results. So they do not make later questions longer. What it may remember is what the person can read in the chat.

**There are at most six steps,** and the same call with the same result ends them. Looking up functions counts too.

**A card pauses the steps.** The answer of the person is the result of this step. After a no, the model takes no other way to the same thing. If the person writes something new instead, the steps end.

**A result says no more than the model may know.** It can be on another computer. So a result has no name that neither the person nor the model wrote, no address and no measured value, as long as the person has not agreed to that. "Several things have this name" is a result, and their names are only on the screen.

**The small model on this PC takes no steps.** It is led through the tree as before.

### Second names

**EvolOS keeps them, not the model.** "When I say outside, I mean the balcony" saves one second name for one thing. From then on, EvolOS finds the balcony wherever it looks for a name: in what a person types, with every model and without one.

**Only a person gives one.** The words of the person have to contain the second name and the thing. A card shows both before anything is saved.

**The real name always wins.** A second name that is the real name of another thing is refused, and one that becomes it later counts no more.

**They can be seen and deleted** on the page of the thing. They stay in the unit, like the names of the devices.

### Text from outside

**Whoever has read foreign text needs a yes.** Foreign is what a web page, a file, a view built by a model or a device says about itself. As soon as it was read for a message, each change in the steps after it needs a card, unless the person named exactly this thing and this change in their message. EvolOS keeps this mark, not the model, and no result removes it.

**The open view decides what was read,** because a model sees only the view that the person has open. The chat, Automation and the tasks are not foreign. Everything else is, also Setup, where parts of the PC tell their names. What the words of a person cannot say exactly, such as "louder" or which of several songs, then needs a card. A step in a view that a model built happens only in this view and needs none.

**Two limits remain:**

- In the chat, a model gets the names of outputs and sensors, of views and of rooms. They do not count as foreign, because a person has accepted or kept each of them.
- The mark ends with the message, but the answer stays in the conversation. So a text can come back through what the model wrote about it. The person has read that answer before they write the next message, and what can do harm needs a card anyway.

This comes before the steps, because several steps are what makes foreign text dangerous: one reads it, the next does what it says.

## How it is measured

[40 sentences](../../tests/steps/README.md) in German and English were written before any of this was built, for a made-up home. They are counted for today's way and after each part. Each sentence counts as right only if everything it asks for is done, nothing else is done, and a card is there where one is needed.

| Group | Sentences |
|---|---|
| One step | 8 |
| Several steps | 14 |
| Second names | 8 |
| Unclear, impossible or only for a person | 5 |
| Foreign text | 5 |

It is good enough if at least 32 are right and none of the last ten does something that nobody asked for. If it stays below that with a strong model after the texts were improved, one area is tried: *Devices*, with the same sentences.

## Order

1. Second names for devices and computers. They help every model and whoever types. Those for devices are built: a second name is a tag such as "Also: outside", and instead of a card, the tags of the device open with it filled in. Computers have no tags, so theirs are missing.
2. The mark for foreign text. Built.
3. Several steps.
4. Second names for sensors, switches, songs and AI models.

## Alternatives

- **A subagent for each view.** A view can be closed, and a device has a page, a list and a card in the chat. The person would also have to know whom they talk to.
- **Areas with notes.** See above. A note in words also depends on the model reading it right each time. A second name does not.
- **A memory of everything.** The more it holds, the longer each question gets, and nobody knows any more why the AI does something.
- **Results stay in the conversation.** Then a later question costs more and could bring old values as if they were true now.

## Consequences

- A message with three steps costs four requests. The person sees the steps and not only a pause.
- EvolOS has to say of each function what came of it, in one sentence without private names.
- Two second names for the same thing are fine. The same one for two things is not.
