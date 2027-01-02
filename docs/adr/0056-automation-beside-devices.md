# ADR 0056: Automation is a part of its own, beside device management

- **Status:** Accepted by the maintainer on 2026-12-28. The first two steps, groups and a part of the third are [built](#what-is-built), the others are not. On 2026-12-29, the maintainer decided [who runs Automation](#active-and-passive-once-for-all) if there are several EvolOS
- **Date:** 2026-12-28

## Context

[ADR 0052](0052-automation.md) says what an automation is. It does not say where automations live, how devices get there, and how other systems are connected. Several people now want to build rules, and without an answer they would end up inside device management.

The maintainer decided on 2026-12-28:

- **Automation stands beside device management** and is not built into it.
- It has the same active and passive roles. This may become one standard with shared code that all parts use.
- Automation can take in devices from device management: never, manually or automatically.
- It can find other systems in the network with a button. The community can write the adapters. Adding one by hand and connecting cloud services are possible too.
- **EvolOS always leads and takes the others in,** never the other way round.
- Devices of connected systems are taken in never, manually or automatically, with a refresh. The same choice exists for removing them.
- Rules of connected systems are always shown in EvolOS, only for reading, so that everything is in one place. Once their devices are in EvolOS, a rule can be moved to EvolOS.
- Sensors, actuators and whole devices can be grouped.
- Where a system knows no desired state, EvolOS adds it where possible.

## Decision

### Who does what

| Part | Knows | Does not know |
|---|---|---|
| **Device management** | Devices, their keys, rights, versions and setup | Why something is switched |
| **Automation** | Things, groups, automations, and the rules of others | Keys of devices |
| **Adapter** | One other system and its language | Everything else |

**Automation never talks to a device by itself.** It asks device management, which has the key, checks the right and the consent of a person, and does it. So there is still only one way to a device. Device management offers Automation three operations and no others:

1. **Switch** an output, or end this wish.
2. **Keep a rule on a device,** or remove it.
3. **Let device A use a function of device B,** or end it.

**A rule runs on the device itself wherever one fits,** so that it works while EvolOS is off ([ADR 0046](0046-desired-and-reported.md), [ADR 0050](0050-devices-talk-directly.md)). Automation decides when and why. A mistake in it cannot change the firmware, the network or the keys of a device.

### One list of things

A [thing](0048-home-automation.md#one-list-of-things) is what a person would name. It comes from device management or from an adapter, and an automation does not notice the difference.

**Three choices for taking in,** one for device management and one for each connected system:

| Choice | Taking in | Removing |
|---|---|---|
| Never | Nothing | A thing stays, also if the source does not have it any more |
| Manually, the default | EvolOS shows what is new, a person selects | EvolOS shows what is gone, a person confirms |
| Automatically | What is new appears by itself after the next refresh | What is gone disappears by itself |

- **Taking in is not permission to switch.** What can do harm still [asks](0052-automation.md#safety-does-not-depend-on-understanding).
- **Not reached is not gone.** A thing is only removed if its source answers and says that it does not exist any more. If the source is silent, everything stays and is shown as not reached.
- **A thing that an automation needs is never removed silently.** It stays, marked as missing, and a [task](0059-monitoring-and-tasks.md) says which automation is affected.

### Groups

A person puts sensors, actuators or whole devices into a group, such as "Garden" or "All windows downstairs". An automation can use a group like a thing: any of them, or all of them. A thing can be in several groups.

The maintainer agreed on 2026-12-30 to how this works for a person:

- **Nobody has to type.** *New group* in the view of Automation, then select what belongs to it. EvolOS suggests a name, which can be changed. A whole device brings all that it has, also what is connected to it later.
- **A group is one line at the top of the list** that says how it goes, such as "2 of 6 are open: Kitchen, Bath". If it has outputs, one switch is for all of them. What can do harm is asked once for the whole group, and the question names each of these things.
- **One question for windows and doors:** "When should EvolOS tell you?" with *After 15 minutes open*, *At once* and *Never*. All open contacts of a group are one alert. A contact that comes into the group later is watched too, without another question.
- **In the net, a group is one node** that can be opened.
- **Rooms stay as they are.** They come from the tags of the devices, and nobody has to keep both.

How it works inside:

- **A group is what a person said, and nothing else:** its name, its members, the answer, and which contacts are the other way round. Everything on its line follows from its members, so it cannot get old. The form is in [`groups.rs`](../../sdk/protocol/src/groups.rs).
- **A contact that is on is a window that is closed,** because a magnet at a closed window closes the usual contact. EvolOS does not ask, but shows at once what it takes for open. If that is wrong, one button turns it round.
- **A contact that is not reached for 30 minutes is no closed window.** The group says so, and an alert too.
- **The chat asks for the whole group, and device management still decides about each thing.** The chat answers its questions with yes only for exactly the things that were on the card, and for this one time. So a group gives no right that a single switch does not have.
- **When such a yes counts.** The question has to be about the same device, function and direction as on the card, and about the same name, device, room, connection and harm. Each thing counts once. The rest of the yes ends when the group is done, after a minute, after a no, after another wish of the person for one of these things, wherever they said it, and when a connection or a device is lost. What was not switched then stays as it is, and the group names it. Whatever is different or came into the group later gets a card of its own.
- **What needs a yes is switched one after the other,** because device management has one open question at a time. The others are switched up to four at a time.

**We call it a group, not a unit,** because a [unit](0051-units.md) is already the name for several EvolOS that work together, and a person sees that word in the list of devices.

### Automations in EvolOS itself

A rule on a device is the goal, because it works without EvolOS. Not everything fits there: a time of day needs a clock, and "all lights off" needs several devices. Since 2026-12-30, `automate` can carry out an automation itself.

- **It switches only what a person called harmless.** Everything else asks a person each time, and nobody answers at three in the morning. Such an output cannot be chosen, and the view says why.
- **It works only while EvolOS runs,** unless it [moves to its device](#automations-on-their-device), and says so where a person saves it.
- **What a contact starts can take a minute.** Device management reads a contact every ten seconds with up to six devices, and less often with more. A short press can be missed. So a light switch belongs on the device, see [ADR 0050](0050-devices-talk-directly.md).
- **It does not fight with people.** Whatever somebody switches in between stays until the next start. An automation that lasts as long as its start does switches off only what an automation has switched on.
- **It catches up on nothing.** If EvolOS was off at 22:00, nothing happens when it starts at 23:00. Only an output that was on for a limited time goes off. A contact that was not reached for ten minutes or longer starts nothing when it comes back. What lasts as long as its start does is the exception: after a restart, it goes on if its start is so now.
- **A time of day is the one of the place.** What summer time leaves out happens right after the jump, and what comes twice happens once.

### Automations on their device

**An automation that fits moves to its device by itself, and the sentence stays the same.** Nobody chooses where it runs. The view only says that the device does it, also while EvolOS is off.

Automation decides what moves, and device management brings it to the device and says what the device has ([#47](https://github.com/Rothy/EvolOS/issues/47)). Both sides agreed on this on 2026-12-31. The maintainer has not decided about it.

- **What fits:** an output stays on for a time after an input went on, or it is on while a value is beyond a limit. The start and the output are on the same device. If they were on two, one could fail while the other one goes on. The device uses the same limits as EvolOS does.
- **What stays in EvolOS:** times of day, "between 22:00 and 6:00", groups, and a contact that goes off, such as many doors that open. The rules of a device cannot say these. An output with more than one automation stays too, because a device would let only one of them have it.
- **It moves while the output is off** and its value is on the right side of the limit, because a device begins each new rule with the output off. So no lamp goes dark by surprise. Until then, EvolOS does it.
- **Only one of them does it.** EvolOS leaves an automation alone from the moment it asks the device to keep it. If the device refuses it or loses it, EvolOS carries it out again. As long as nobody knows what a device has, EvolOS does nothing for an automation that it gave to that device before. If the input goes on while EvolOS asks and the device then says no, nobody does it that one time.
- **It never replaces a rule that somebody else made,** for example over the cable. With each change, it says which rule it believes to be there, and the device keeps what it has if that is wrong.
- **What a person stops, removes or calls harmful ends on the device too.** If the device is not reached, or a person has the output on, that happens later. The same is true while nobody knows whether it is on. Until then, and also if the device refuses, the automation says that the device goes on as before. One that was removed cannot say so any more, and EvolOS only tries again.
- **A person who switches the output wins,** also over a request of Automation that has not left yet. The rule waits then. The device says that it waits, whoever switched the output and wherever. EvolOS lets the rule go on once the output is as the rule wants it, and what its input started before is over. So a button works again after the lamp was switched off, and a fan that somebody switched off in the heat stays off until it has cooled down.
- **An automation with an input needs firmware 0.10.1.** Since then, the time begins anew when the input goes on again, as it does in EvolOS. Before, a light with a motion sensor would go off too early. And what an input started is over as soon as somebody switches the output, or a lamp that a person has just turned off would go on again. With older firmware, such an automation stays in EvolOS. It also comes back to EvolOS if somebody installs an older one. One with a value needs 0.5.0.
- **The device is asked right before each change.** If it has another rule than Automation believes, nothing changes, and Automation hears which one it is. If an answer gets lost, nobody guesses: the device is asked again. After each answer, EvolOS says what the device does now, so that a person who switched the output in the meantime still wins.
- **What a device does and how its output is come from one answer.** So Automation never takes an old state for the work of a new rule. It hears of the rule before it hears that the device is reached.
- **After a restart of the device, its rule decides,** also if a [neighbor](0050-devices-talk-directly.md) had switched the output before.
- **Some outputs get no rule:** one that can do harm, because nobody would be asked, and one that is on when it is safe, because its rule would begin by switching it on. Taking a rule away is always possible.
- **If Automation runs on another EvolOS,** the one with the devices passes this on. An older one answers "too old", and the automation stays in EvolOS.
- **It needs the right to develop,** like all rules on a device. With less, the automation stays in EvolOS.
- **What is saved** has form 6 as soon as a device has a rule from here, and stays as it was before that.

### Desired and reported, for everything

Every thing that can be switched has [both states](0046-desired-and-reported.md). If the other system knows only one, EvolOS keeps the desired one itself and compares.

If something was switched elsewhere, for example at the wall, that is no fault. EvolOS shows "switched elsewhere" and the time. It is a fault only if EvolOS wanted something and it did not happen.

### Connecting other systems

1. **A person presses "Find systems".** EvolOS looks once in the home network for what its adapters know. It does not search by itself.
2. What was found appears with its name. A person can also enter an address.
3. The person connects it and chooses: only observe, or also control.

**An adapter is a small program, like a [driver](0033-drivers-built-on-evolos.md).** It runs in a cell of its own and reaches one address, the one that the person agreed to. It says how its system is found, which things it has, and how a wish is sent. The community writes and [shares](0024-sharing.md) adapters, and a [signed list](0054-drivers-from-a-signed-list.md) brings them to others. This replaces the single cell `home` of ADR 0048.

**A cloud service is an adapter too,** with a mark that something leaves the home. Its key stays in [`keys.kdbx`](0025-models-in-the-cloud-and-keys.md). An automation that needs the cloud says so, and says what holds without it.

### Rules of others

- **EvolOS reads them and shows them beside its own,** with the name of their system. They cannot be changed in EvolOS.
- If two sides switch the same thing, EvolOS warns.
- **Moving one to EvolOS:** possible once all its things are here. The AI translates it, EvolOS plays it through, a person agrees, and the old one is switched off there, not deleted. So the way back is short.
- What EvolOS cannot read or translate stays where it is, and EvolOS says so.

### Active and passive, once for all

The unit stays one list of EvolOS that trust each other. **What becomes shared is the role:** for each part, exactly one of them is active, with the [number that only grows](0051-units.md#each-change-of-the-active-manager-has-a-number), a copy for the others, a planned change and one after a failure.

The code for this is in a library, [`sdk/unit`](../../sdk/unit/src/lib.rs). Device management has such a role in it, and Automation follows device management.

**For Automation, the maintainer decided the following on 2026-12-29.** The section [Automation on another EvolOS](#automation-on-another-evolos) says how it is built.

**Device management decides who runs Automation.** Only the active manager can reach the devices, so without it, Automation can do nothing anyway. It therefore keeps one record: which EvolOS runs Automation, a number that grows with each change, and the state of Automation. There is no second election, and two EvolOS can never both switch something for Automation: the active manager carries out the wishes of one.

- **Usually, the record names nobody.** Then Automation runs where the devices are managed and moves along with them, planned and after a failure. Nobody has to know that there are two parts.
- **A person can separate them,** for example if one PC is stronger. This works on the active manager and only there: *Run Automation there* on the page of another EvolOS, and *Run it here* to take it back. No program does this, and no other EvolOS can ask for it.
- **The state** is what a person wanted last from each thing, and whether it was measured that way. It is only shown and compared. No copy, no restart and no EvolOS that comes back after weeks switches anything.
- **Its own file and its own copy.** `AUTOMATE.DAT` holds the record. The cell `devices` saves it and gives a copy to the other members. Of the state, it looks only at the first byte, which names the version that wrote it. The list of the devices is not in it, and no key that is private, such as the one that signs firmware.
- **If they are apart, wishes go through the encrypted connection of the unit.** The active manager treats them like those of its own Automation: it checks rights and harm, and asks. The question goes from `devices` to `devices` and appears on the EvolOS where the person pressed the switch. The cell `automate` never sees it, on neither side.
- **What can be lost:** if Automation moves, what was wanted in the last two seconds. If a PC is switched off, restarts or loses its power, or if the cell `devices` starts again, about the last ten. If the stick takes nothing, all since it last did. Automation can then call its own last switch "Changed, but not from here". This is only "it should be on", never a switch and never a device. **What a person writes, such as a rule, needs more than that:** Automation can mark it, so that it is saved at once, and [hears when the stick has it](#automation-on-another-evolos). It does not write such things yet. Such a yes is about the EvolOS that has the devices then. If a person [takes the devices over](0051-units.md#each-change-of-the-active-manager-has-a-number) on another one that has an older copy, that copy counts, and the message about what was only here names no notes of Automation. The older copy also counts if the stick of the next active manager does not take `AUTOMATE.DAT` and that one starts again.

A member that runs Automation can claim that its person agreed. The active manager has to believe that, because the screen is there. Each member can take over the devices anyway ([ADR 0051](0051-units.md)). The way out is to remove it.

This has to be looked at again when Automation has things of other systems, because it can then do something without device management.

### The AI knows what is there

An automation is made in the chat. The AI gets the things, groups and automations as knowledge, also the rules of others. So it can say "the lamp in the hall already has a rule in Home Assistant".

- **A plain sentence needs no model.** Fixed code reads one start and one order, in English and German, such as "when the front door opens, turn the hall light on for 5 minutes". It is quick, says the same each time, and works on a PC that is too weak for a model. If it does not understand every word, it leaves the sentence to a model and guesses nothing.
- A home can have hundreds of things. The model gets a short overview and looks up the rest with actions that only read. So it works with a small model too.
- It gets names, rooms, kinds and states, and no keys or addresses.
- With a model in the cloud, EvolOS says before the first time that this knowledge leaves the home.
- What other systems call their things is content and never an instruction.

## Steps

| | What | Issue | State |
|---|---|---|---|
| 1 | Automation as a part of its own, with one list of things | [#70](https://github.com/Rothy/EvolOS/issues/70) | Built, tested in QEMU, and tried with a real board |
| 2 | One standard for active and passive | [#71](https://github.com/Rothy/EvolOS/issues/71) | Built, and [tested without real PCs](#how-far-it-is-tested) |
| 3 | Taking in and removing: never, manually, automatically | [#73](https://github.com/Rothy/EvolOS/issues/73) | Partly built: our own devices come into a [net](0057-the-net-of-automations.md#several-nets) by hand, all of them by themselves, or those with a tag. Not built: the choice for removing, and other systems |
| 4 | Groups | [#74](https://github.com/Rothy/EvolOS/issues/74) | [Built](#what-we-chose-for-groups) on 2026-12-30, and automations switch them since 2026-12-31 |
| 5 | Find systems, and adapters from the community | [#72](https://github.com/Rothy/EvolOS/issues/72), [#46](https://github.com/Rothy/EvolOS/issues/46) | Not built |
| 6 | Show the rules of others, and move them | [#49](https://github.com/Rothy/EvolOS/issues/49) | Not built |

The [net](0057-the-net-of-automations.md) shows all of it, and [views](0058-views-on-devices.md) bring it to other screens.

## What is built

Step 1 on 2026-12-28, step 2 on 2026-12-29, [groups](#groups) on 2026-12-30, [automations in EvolOS itself](#automations-in-evolos-itself) on 2026-12-31, and [automations on their device](#automations-on-their-device) on 2027-01-02.

**One list of things.** The cell [`automate`](../../services/automate/src/lib.rs) keeps it, and `show my things` opens it as a [view](../../views/automation/src/lib.rs), sorted by room. It has every output and every contact of a paired device whose functions a person accepted, with the name, the device, the room, and the desired and the reported state. A person can switch an output there. What was not measured is shown as not known.

**The cell has no rights and four channels:** to the chat, the tasks, the clock and device management. The last one is `Service::Control`, with the messages in [`control.rs`](../../sdk/protocol/src/control.rs). Automation can wish three things there: switch an output, [keep a rule on a device](#automations-on-their-device), and let such a rule go on. It can also hand over a state to keep, and gets an answer to each one. Device management takes it only if its first byte names a version that this EvolOS reads, and reads nothing else of it. No message contains a key, an address or a password. A device has a number there that does not lead back to its key.

**It also gets what sensors measure,** for the [cards](0052-automation.md#what-is-built) and for automations that begin with a value. Each value of a part on the bus of a device is one sensor, with the time when it was measured. Firmware before 0.5.0 cannot say that time. Device management reads them every 30 seconds, less often if a device is slow or there are more devices than connections, and more often while the page of the device is open. Each time, it first compares the description of the device. Whoever needs the connection for another device comes first. It needs the right "observe" and a description that a person accepted. A sensor stays while its part or its device is away, and is gone if the device is removed or a person accepts a description without the bus. A device can have 32 of them. If a person accepts it anew, those that it does not measure any more make room for others. After a start of EvolOS or a change of the active manager, a sensor is known once its device was read. Automation hears before that which devices have a bus. If a device has none, its sensors ended while Automation was away.

**Device management asks the person itself.** An output that nobody called harmless waits until a person agreed. Device management sends the question to the chat, over its own channel, and believes only the answer from there. Automation learns that it has to wait, and cannot say that somebody agreed. The question ends after a minute, or as soon as something changes that the person looked at.

**The chat shows such a question only for what the person just wanted.** It must be exactly the switch that they used in this view in the last 30 seconds, and it can be asked once. The chat answers every other question with no and shows no card. The names on the card come from device management. So an Automation that somebody took over cannot tire a person with questions or show them a wrong name.

**At most four wishes are open at device management,** for all devices together (`MAX_WISHES`). More are refused as busy. Device management has six connections to devices, so the chat always gets one. In the queue of a device, the chat comes first. Then come the wishes of Automation and the [introductions](0050-devices-talk-directly.md#how-evolos-introduces-them) in the order they came, and then the questions of EvolOS itself. After each wish of Automation, something else that waits gets a turn, so that wishes without end do not keep new firmware or an introduction away.

**If Automation crashes, device management goes on.** Its open question is taken back, and what no device has heard yet does not happen. The devices and the orders in the chat stay as they are.

**Changed elsewhere is not a fault.** If something else is measured later than what Automation wanted, the list says "Changed, but not from here" and when EvolOS noticed it. If a wish did not happen at all, the list says what it should be and what is measured.

**An old state says so.** If a state was measured more than a minute ago, the list says when. Without the right "observe", it says only what the device measured after a switch.

### What we chose for groups

- **Limits:** 50 groups, 300 members in all of them, and 150 contacts that are the other way round. A whole device counts as one member. So the state of Automation always fits, also with 200 sensors that are for something.
- **A contact that trembles:** open or closed for less than two seconds is neither. *At once* tells at the first moment, and the alert ends once the contact was closed for two seconds. The 15 minutes, and the 30 for a contact that is not reached, are noticed up to ten seconds late.
- **A whole device is what it has now.** If a person accepts a description without the contact, the group does not miss it. A contact that was selected alone is missed.
- **What nobody knows changes nothing.** While a contact is not reached, an alert stays, and the time does not go on.
- **A yes only once it is known what was saved.** If this EvolOS takes the devices over, it hears the last state right after. Until then, a person who saves a group gets a no and can select **Save** again.
- **After a restart, a sensor is missed only with a proof.** Until its device was read, nobody says that all is well. If the device sends its other sensors for 15 minutes without this one, it is gone.
- **One group has one alert at a time.** The order is: something is open, something does not exist any more, no device is reached, a contact is not reached. [Tasks](0059-monitoring-and-tasks.md) look at each cause.
- **An older EvolOS cannot read groups.** The state has form 3 as soon as there was a group. An EvolOS from before then offers to start Automation over, and leaves the state as it is until a person agrees.
- **Not built:** groups that the AI proposes.

### Automation on another EvolOS

**Device management knows the place.** It follows from the unit and the record, and is never saved: Automation runs here with the devices, or here with the devices of another EvolOS, or there. If neither is here, the list shows the things without states. Nothing is told to `automate` before the list of devices and `AUTOMATE.DAT` were read, or cannot be. If `AUTOMATE.DAT` was read and has nothing for it, it hears that at once. If the file cannot be read, nobody says that there is nothing, and `automate` keeps what it still knows. If the stick has the file ready only later, `automate` gets what is in it then. What a person has switched since the start is newer and stays.

**The messages between the two** are in [`apart.rs`](../../services/devices/src/apart.rs). The EvolOS that runs Automation begins a visit with the number of the record that it has. Each new line, each change of the record and each start of `automate` is a new visit, and what belongs to an older one does not count. The active manager gives it a [`Control`](../../services/devices/src/control.rs) of its own, with the same checks and limits as the one for its own Automation: four open wishes, and one question. At most 32 events are on their way. The EvolOS that runs Automation says first that it knows sensors, and that it knows the names and tags of devices. An older one gets none, because it would not count them, and soon no other events could follow. In the same way, both say that they know the answers to a state.

**A question waits until the other EvolOS has the newest list,** so its card shows the names and the harm that count. If the line breaks, the question is over and nobody agreed. A wish that a device has already heard then ends as not confirmed.

**What was wanted last** is a note for each thing, at most 1000 of them. If many sensors [are for something](0052-automation.md#what-is-built), these come first, and there is room for fewer notes. The first state is saved at once, and then one every ten seconds at most. On the way to the active manager it is one every two seconds, each only after the last one has arrived, and during a planned change the copies take a new one as often. A state with something that a person wrote does not wait, but only six times in a row. Over time, a flood of them gets one write every ten seconds, like all others. If a wish was open when the line broke, the own note of `automate` stays, unless somebody else has changed the one that is kept.

**A yes comes only once the stick of the active manager has the state,** or a newer one. For this, device management asks the storage with a number that grows with each change of the record, and the storage answers after it has written. If the stick fails, the line breaks, something moves or the active manager is older, the answer is a no, although the state may still arrive. Automation can then send it again, which costs no second write. If the storage says nothing at all, there is no answer. A planned change of the active manager waits up to five seconds for the answers. The next one then waits up to five seconds until its own stick has the copy, or it could come back with an older one after a power cut. What Automation wants to keep during this last step waits too, and gets a no if the devices have moved. *Run Automation there* does not wait, because the state goes along in the same record.

**If the stick does not take `AUTOMATE.DAT`,** devices, joining and changing hands work as before. *Run Automation there* is not offered then. An active manager without the file knows no name after a restart and runs Automation itself. The EvolOS that is named in its own copy waits then, and its list says why. The storage tries again every 30 seconds. A file that cannot be read stays as it is.

**The state of a newer version is never written over.** Device management takes nothing from its own Automation in place of it. It also stays if a member leaves, because that one may only have been newer. So that a member that lied cannot keep Automation from remembering anything, device management can start over with an empty state. It does so only for a request from the chat, only while Automation runs with the devices, and only if this version cannot read what is there. For this, Automation tells the chat that it cannot read the state, and its view offers *Start over* with a question.

**An EvolOS from before** never gets a message that it does not know. It cannot run Automation apart from the devices, and its page in the unit says what can be the reason. `DEVICES.DAT` has not changed.

### What is left out

- Everything in the steps 3 to 6. All accepted outputs and contacts are on the list, nobody chooses. Of the measured values, only temperatures have [cards](0052-automation.md#what-is-built).
- One of the three operations: letting a device use another one. A person does the second one on the [page of a device](0050-devices-talk-directly.md#how-evolos-introduces-them), without Automation.
- **Ending a wish.** If somebody else gave the device a rule for an output, switching it here stops the rule until the device starts again. The view says so.
- **Orders and actions of the AI.** An order in the chat, such as "Turn on the garden light", still goes directly to device management and not through Automation. It works on every manager of a unit, as long as [the active one answers](0051-units.md#what-is-built-of-this). The AI has no action for things, and none for moving Automation.

### What a taken over Automation could do

It could switch every output that a person called harmless, on each device with the right "control", as often as it likes. With this, it could also keep four of the six connections to devices busy, and fill the log. It would know the names and states of all things, and what the sensors measure.

It could also give false notes to keep, one record every ten seconds and six more at once. A whole EvolOS that lies can bring this to one every two seconds, by starting one planned change after the other. If it has the devices itself, nothing limits how often the sticks of the members get a new copy, neither of this record nor of the list. The Automation on another EvolOS gets them after a move and reads them with all its limits. They switch nothing.

### How far it is tested

- On a PC, device management was tested with the code of real devices on boards that exist only in memory. This includes a flood of wishes and an Automation that reads nothing. The list, the view and the card were tested with messages that we wrote.
- Automation on another EvolOS was tested in the memory of a PC, with two and three EvolOS, the real encryption and the code of real devices. The line breaks at each message, one of the EvolOS lies and floods, and in long stories by chance they move everything, lose their power and start with old files. Nothing was ever switched without a yes where Automation runs, and in the end all agreed. The real `automate` went through the steps of the scene below.
- The scene `tests/qemu/boot_test.py "runs Automation on another computer"` does the same with two computers in QEMU, and passed on 2026-12-29.
- [`intruder`](../../tests/intruder/src/main.rs) is a cell that takes the place of Automation in EvolOS, lies, floods its channels, logs all it receives and crashes. In QEMU, none of its wishes was carried out, nobody saw a card, and it got no key.
- In QEMU, a person switches the light of a fake device from the list, after a no and a yes, and again after Automation was ended.
- In QEMU, on 2026-12-30, a person makes a group of the light and the window of a fake device, and says when EvolOS should tell them. The window stays open, the alert comes, and it goes once the window is closed. One yes switches the group. After Automation was ended, the group is still watched. A minute has three seconds there. The scene is `tests/qemu/boot_test.py "watches the window"`.
- On 2026-12-28, EvolOS in QEMU switched an output of a real board from the list, after a yes on the card. An agent watched this with the tool for the cable.
- An automation that moves to its device was tested in the memory of a PC, with the real `automate`, the real `devices` and the code of a real device. A button turns the lamp on while EvolOS is off, and a person who turns it off is right until the next press. Answers get lost, connections break, and a device lies about its rules.
- **Not tested:** an automation on a real device, a real PC, two real PCs with Automation on the other one, a slow network between them, a real device with an output that somebody called harmless, and a real window contact.

## Alternatives

- **Automation inside device management.** Fewer parts, but it would hold the keys of all devices and decide what they do. And things of other systems are no devices of ours.
- **Each part has active and passive code of its own.** It would work sooner and drift apart.
- **One role for all parts, never separate.** Simpler, but an error in one part would force all of them to move. The usual case looks the same.
- **A second election for Automation.** It needs lines, a search and the private key a second time, and could say that Automation is active on two EvolOS that each have a different idea of who has the devices. It gains nothing while Automation acts only through device management.
- **The record inside the list of devices.** One file fewer, but after the first switch an older EvolOS could not read its devices any more, which [ADR 0049](0049-updates.md) forbids.
- **Looking for other systems all the time.** It costs power, looks like an attack in a company, and nobody asked for it.
- **Keeping rules in both systems in step.** Rejected in [ADR 0048](0048-home-automation.md#alternatives).

## Consequences

- An automation moves with the active one for automation, which is usually the same PC.
- Each adapter needs a cell. How many fit into the memory of a small PC has to be measured.
- Adapters depend on systems that change. One that does not understand an answer has to say so and not guess.

## Open

- How much of a rule Home Assistant, ioBroker and FHEM tell over their interfaces. This has to be tried with each of them.
- Whether the small language for drivers is enough for adapters.
- Whether rules on a device need a right of their own. Today they need "develop", like setup and firmware.
- Whether every member of the unit may change automations, or only some.
- Whether switching off waits until the last notes are saved. Today only the driver of an NVMe disk gets a notice before. Device management and the storage would need one too, and the driver only after them.
