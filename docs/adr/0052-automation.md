# ADR 0052: An automation begins with what a person wants, not with a rule

- **Status:** Accepted by the maintainer on 2027-01-02. The points marked with a date were decided before. [ADR 0056](0056-automation-beside-devices.md) says where automations live. What is called a dashboard here is a [view](0058-views-on-devices.md)
- **Date:** 2026-12-27

## Context

[ADR 0048](0048-home-automation.md) planned rules and dashboards that an AI builds in the chat. That is still the old model with a better editor: somebody has to know that they need a rule, a dashboard and a notification, and has to look after all three.

The maintainer decided on 2026-12-27:

- We call it **automation**, not home automation. It can consist of rules or of other things, and works in a workshop or a company too.
- The basic logic comes first, before more rules and before other centers. We do not copy what others have.
- It is built around the AI and modern. **Somebody who has never set up anything technical has to be able to use it.** The maintainer's measure is their own mother.
- **Plug it in, it works.** At most a short question what it is for. Then it runs, and what matters is on the dashboard. Alerts are there too, can be turned on, and never flood anybody.

## Decision

### The unit is a purpose

**An automation is one sentence that a person understands:** "The hallway is lit when somebody walks through at night." "I hear about it before the freezer thaws." Everything else belongs to this sentence and lives and dies with it:

| Part | Example for the freezer |
|---|---|
| **Purpose**, in one sentence | Tell me before the freezer thaws |
| **Things** that it uses | The temperature in the freezer |
| **What it does**, as data that fixed code can check | A [rule on a device](0046-desired-and-reported.md), a time, a watch over a value, or a wish to another device |
| **How it knows that it works** | A new value at least every ten minutes |
| **What it shows** | One card: "Freezer, -18 °C, fine" |
| **When it speaks up** | Warmer than -12 °C for 20 minutes |

So nobody builds a rule here, a dashboard there and an alert somewhere else. Whoever ends an automation ends all of it.

### Plug it in, it works

1. **Recognize.** EvolOS knows what was plugged in, or which sensor is on a device, as far as it [can recognize it](0032-devices-over-usb.md).
2. **Show at once.** Whatever only measures gets its card immediately. Nobody has to agree to looking at a value of their own device.
3. **Ask one question,** with answers to select, not to write: "What is this for?" *Freezer. Room. Outside. Something else.*
4. **Do it.** The answer brings a finished automation. EvolOS says in one sentence what it will do. Selecting the answer is the consent for everything harmless.
5. **Prove it.** "Hold it in your hand: the value should rise." What was never tried counts as not working.

Asking nothing is also an answer: the thing stays in the list with its card.

### The AI plans, fixed code runs

**The AI is needed to set something up, never to keep it running.** It turns a wish into the parts above, and fixed code checks them. After that, no model is involved, so an automation costs nothing, always does the same and works without the internet.

| | Where the automation comes from |
|---|---|
| No model, or a small one | **Recipes** that come with EvolOS and that people share: for each kind of thing, the question, the answers and what follows. A small model only finds the right one |
| A larger model | Builds one that no recipe covers, from the same parts, and asks if something is missing |

This makes plugging in work on a weak PC too. What the AI builds can become a recipe for others, like a [shared view](0024-sharing.md).

**After that, the AI watches the purpose, not only the rule.** If something does not do what its sentence promises, EvolOS notices it by the part "how it knows that it works", says what is wrong in plain words, and proposes one next step. "The hallway stayed dark twice although somebody was there. The sensor may be covered."

### It may propose, but it does not nag

- EvolOS proposes an automation only when something new arrives or a person asks. Later, it may do so when a person does the same thing by hand again and again.
- There is one proposal at a time, in a quiet place, never as an alert.
- Whoever declines does not see it again.

### Alerts

**An alert needs a person who has to do something.** Everything else is a card or an entry in the history.

| | Shown | Example |
|---|---|---|
| **Now** | At once, until somebody has seen it | Water in the cellar |
| **Today** | Together, once a day | The battery of the window sensor is low |
| **Never by itself** | On the card and in the history | The light was on for 20 minutes |

- Only what protects people or things is on from the beginning. Everything else is offered as a switch on the card and is off.
- Each alert says what happened, since when, and what to do. It has a button for this where possible, and one for "not again".
- The same cause makes one alert, not ten. If the PC loses the network, EvolOS does not report 40 missing devices.
- An alert ends by itself when its reason is gone.
- If somebody always closes an alert without doing anything, EvolOS asks whether it should stop.

### The view builds itself

**The [net](0057-the-net-of-automations.md) shows what happens by itself. The view shows how it is now.** Both are made of the same circles. The maintainer chose this on 2027-01-01 from two drafts ("ja sind gut"). It replaces the cards that stood here before, because a page of cards is how it was done without an AI.

- **One sentence at the top,** to be read from the other side of the room: "Two lamps are on. One door is open: Terrace door."
- **Each room is a circle** with its temperature, and its things are around it. If a lamp is on, the room glows. A tap on a lamp switches it.
- **Nobody has to arrange anything.** Whoever wants another view says so: "Only the lamps, and larger." In [kiosk mode](0058-views-on-devices.md) there is no line to write, and one sees and switches only [what the view shows](0058-views-on-devices.md#a-forced-view).

**Fixed code writes the sentence, not the AI.** So it changes as soon as EvolOS notices something, costs nothing, and is there without a model and without the internet. A model is only needed to change what the view shows.

Built since 2027-01-01: the page "Now" of Automation, [`now`](../../views/automation/src/net/now.rs). The following is our choice:

- **The sentence claims nothing that nobody measured.** A device that is not reached comes first and then what was not measured, so that "Nothing else is open" is true. Then come lamps, then what else is on, then windows and doors. "All lamps are off" is only there if each of them was measured and no device is missing.
- **A name never decides how a sentence is built,** because "Garden lights" is a plural and a sentence has to be translatable. So it says "One lamp is on: Reading lamp."
- **Everything keeps its place** while lamps go on and off. The places follow from the names and the window.
- **With many things,** a room shows up to eight and says how many more there are. Selecting the room shows all of them.
- **What is a lamp, a window or a door follows from its name,** as in the net. A contact that could be a button stands only in its room.

**Another view comes from a sentence**, also since 2027-01-01. "Only the lamps, and larger", "without the doors" or "only the kitchen" change it at once, because that switches nothing. Our choices:

- **Plain sentences need no model,** in English and in German. Everything else goes to a model, which has one action for it, `change_rooms`. It gets that only while the page is open.
- **A view is no list of things.** It keeps what was said: rooms, kinds such as lamps, groups and single things, what is left out, and how large. So a new lamp in the kitchen is there by itself.
- **The sentence at the top says "here"** if there is more of the same elsewhere: "All lamps are off here." Otherwise somebody would take the kitchen for the whole home. If a view leaves out a whole kind, the sentence is silent about it.
- **Larger means that the names are larger.** The circles become tighter first, and only then it scrolls.
- **"Keep this view" saves it.** Until a person gives it a name, it is called by what it shows. To remove one needs no question, because it stays in sight and can be kept again.
- **"Only" begins another view,** and the kept one stays as it was. "Larger", "also" and "without" change the one that is open.
- **Kept views are in the [menu](0034-views-that-stay.md),** before the views that the AI has built, and their name opens them from everywhere. Their order never changes, because they are for every day. Escape leads back to where the person came from. Words such as "on" and "off" open no view, because "Mach die Lampen an" wants light also if a view has the name "Lampen".
- **A view belongs to a [net](0057-the-net-of-automations.md#several-nets)** and goes with it. There are at most 32. The state of Automation has form 5 as soon as there was one, and an older EvolOS then offers to start over, as [with groups](0056-automation-beside-devices.md).

**A kept view can be the only thing on the screen.** [Kiosk mode](0058-views-on-devices.md#what-is-built) does that on this EvolOS. Not built yet: to show a view on another device. The cards are still on the page "Things", until what they ask and say has another place.

### Safety does not depend on understanding

The rules from [ADR 0046](0046-desired-and-reported.md) and [ADR 0048](0048-home-automation.md) stay: desired and reported state, a safe state, a longest time for whatever can do harm, one owner for each output, and the AI activates nothing by itself. A person does not have to know them. EvolOS sets them and says only what follows: "The pump stops after ten minutes at the latest."

**What can do harm is never started by one answer.** Heat, motors, locks and mains voltage get a second question that names the danger, and only the person can answer it.

### Where it runs

An automation belongs to EvolOS or to its [unit](0051-units.md), and moves with the [active one for automation](0056-automation-beside-devices.md#active-and-passive-once-for-all). EvolOS puts each part as low as possible: on the device itself, then between devices, then on the PC. The card says what still works if the PC is off.

## Steps

| | What | Needs |
|---|---|---|
| 1 | The form of an automation: purpose, things, parts, proof, card, alert. Checked by fixed code and tested without devices | Nothing |
| 2 | Plug in and see: a card for every sensor on a device, and a view that builds itself | Step 1 |
| 3 | The first three recipes, with one question each: watch a temperature, a lamp with a button, an output for a limited time | Step 2, [rules in EvolOS](https://github.com/Rothy/EvolOS/issues/47) |
| 4 | Alerts with their three levels, and the check of the purpose | Step 2 |
| 5 | A larger model builds automations from the same parts, and changes the view | [Issue 47](https://github.com/Rothy/EvolOS/issues/47), [issue 48](https://github.com/Rothy/EvolOS/issues/48) |
| 6 | Things of other centers in the same form | [Issue 46](https://github.com/Rothy/EvolOS/issues/46) |

### What is built

The beginning of the steps 1 to 4, on 2026-12-29:

- **One recipe: watch a temperature.** A paired board with a thermometer gets a card, and the card asks "What is this sensor for?" once. The answer brings the sentence, the limit, the time and the alert. The numbers are in [`purpose.rs`](../../services/automate/src/purpose.rs). Only -12 °C for a freezer comes from this decision. We chose the others: above 10 °C for a fridge, below 5 °C for a room.
- **A freezer that is still warm is no alert.** EvolOS begins to watch once the sensor was cold there. If that takes more than twelve hours, a person hears that nothing is watched yet.
- **One value at the limit is not the end of a thaw.** The time beyond the limit begins anew only if all is well, or if the value stays on the right side for half of that time.
- **The proof** is a rise of 1 °C within twelve minutes, in the hand of a person. In a large home, values come only every five minutes. Without it, the card says so.
- **A sensor that sends nothing for 30 minutes** is an alert too. If no device is reached at all, that is one alert, not one for each sensor.
- **The alert** stands above every view until somebody has seen it or its reason is gone. It says what happened, since when and what to do. The card can turn alerts off. We chose what this decision leaves open: whoever has seen an alert hears of it again after a day, or if it gets 5 °C worse. If a freezer or a fridge was too warm and nobody saw the alert, it says so afterwards, because food that froze again looks as before.
- **What is not watched any more is an alert too,** once: if the device was removed, or if its firmware is too old to say when a value was measured.
- **An answer counts once it is saved.** If nothing says for a minute whether it was, the person hears a no. The state of Automation has form 2 as soon as a sensor is for something, with at most 200 of them. Without one, it stays as an older EvolOS can read it.

Still missing: the other recipes, automations that a model builds, alerts once a day, the question to somebody who always closes an alert, and a history. EvolOS watches the values itself, because no device can tell a person anything yet. So **nobody hears of anything while EvolOS is off.** After a restart, the time of a value that is too warm begins again. A passive EvolOS shows neither the cards nor the alerts of the active one. After a start, the question for the passphrase of the keys hides an alert until somebody answers or skips it.

**How we know that it is good:** somebody who does not know EvolOS plugs in a prepared sensor, and within two minutes and without help sees its value and has chosen what it is for. We watch and count where they stop.

## Alternatives

- **If this, then that,** as everywhere. Easy to build, and it leaves the thinking to the person: which trigger, which condition, what if it fails.
- **The AI decides each time what to do.** It could react to anything, but nobody could foresee it, it would cost computing time every second, and stand still without a model.
- **EvolOS learns silently from habits.** It sounds modern, and surprises people in their own home. It may propose what it noticed, but not do it.
- **A dashboard editor.** The tedious work that we want to avoid.

## Consequences

- Recipes are work, and their quality decides whether this feels easy. We begin with three good ones.
- Recognizing has a limit: an ESP32 cannot know that a relay on a pin is a pump. Then the question to the person is the only source.
- On a PC that is switched off, nobody sees an alert. A [phone](https://github.com/Rothy/EvolOS/issues/52) needs a way for this.
- Devices without EvolOS Embedded first need it, and [EvolOS cannot install it yet](https://github.com/Rothy/EvolOS/issues/28). Until then, "plug it in" is only true for prepared devices.

## Open

- Where the history is kept, and for how long
- How an automation is shown that two people in one home want differently
- Whether the measure of two minutes is right
