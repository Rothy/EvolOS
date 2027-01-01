# ADR 0057: Automations are shown as a net

- **Status:** Accepted by the maintainer on 2026-12-28. Changed on 2026-12-30: the net is the surface of Automation. [Most of it](#what-is-built) is built
- **Date:** 2026-12-28

## Context

Lists of rules do not answer the question that people have: why is this lamp on, and what happens if I change something?

The maintainer decided on 2026-12-28 that automations are shown as a net, similar to our logo and the [picture of the cells](../../views/setup/src/map.rs):

- Whoever selects a device sees its net: on the left what starts something, in the middle the device, on the right what the device switches or starts.
- Times are on the left, one below the other in the order of the clock. If something happens only on some days, it still has its place by the time, and the days are written next to it.
- One start can lead to several things.
- Several devices or a group show the net for all of them, and the whole net can be seen too. It can be zoomed and moved.
- The connections say what happens, where there is room.
- Whatever cannot be reached is red at once.

On 2026-12-30, the maintainer saw drafts of a usual page with a side bar, cards and tables, and rejected them: good for yesterday, when there was no AI. After trying a draft to click, they decided:

- **The net is the surface of Automation,** not one page among others.
- **Each column has filters that work together:** by type of start on the left, by place in the middle, by kind of effect on the right. With 25 light switches, not everything can be in one picture.
- **Whoever selects something on the left or on the right** sees it stand out and can read what it does, for example in the kitchen.
- **The first net is called "All",** not "Home", because that would be a limit. There can be several nets, later also at different places.
- **Devices come into a net from device management:** a person puts them in, or everything that comes into a group there comes into the chosen net by itself.
- **Automations are made, changed and removed in the net.**

The rest says how it stays easy to read.

## Decision

### Three columns

```text
   STARTS                      THING                     LEADS TO

 ( 06:30 Mon to Fri )--turns on---+
                                  |
 ( 11:37 )-----------turns on-----+--> [ Pump ]--when on--> [ Valve ]
                                  |       |
 ( Sunset, 16:21 )---turns off----+       +--no water----> ( Task )
                                  |
 ( Below 20 % damp )-turns on-----+
```

- **Clock times first,** by the time of day. Sunrise and sunset stand at today's time.
- **Below them values and events,** such as "below 50 lx" or "button pressed".
- **The same start appears once,** also if it leads to five things.
- If a thing leads back to itself, it appears on the right a second time with a mark for the loop, instead of a line across the picture.

### Words on the connections

**A connection reads like a sentence from left to right:** "11:37, turns on, Pump".

| What | How it is written |
|---|---|
| Action | turns on, turns off, sets to 21 °C, opens, tells |
| Limit | for 10 min |
| Condition | only if dark |

One action and at most one addition. Everything else appears when a person selects the connection, together with the sentence of the [automation](0052-automation.md).

### Not too much at once

1. **Three filters work together.** "Times", "Kitchen" and "Light" show exactly the times that switch a light in the kitchen.
2. **More than twelve in a column become types with a number,** such as "Contacts 25". Selecting a type is the same as its filter. What is still too long is bundled by room.
3. **Words appear when they are needed.** At rest there are only lines. Along the selected path, the words stand on the lines and the whole sentence below.
4. **What is selected stays bright, the rest steps back.** Something wrong is red up to its type and its room, so nobody has to open everything to find it.
5. **Everything keeps its place** as long as the filters stay the same. Nothing floats or rearranges itself.
6. **In a small window and for a screen reader,** the same content is a list in three parts.

### Several nets

A net has a name, and it says which devices belong to it.

| What comes in | Meaning |
|---|---|
| Everything | Each device of device management, also later. The first net begins like this |
| What has a tag | Each device with one of the chosen tags, such as "Room: Kitchen", also if it gets the tag later |
| Only what I choose | Nothing by itself |

- **A person can put in or leave out each device,** whatever the choice above says. What they said stays, also if the tags change.
- **A device can be in several nets.** An automation belongs to one net and uses only what is in it. If its device leaves the net, the automation stays, does nothing and says why.
- **A net gives no right.** It sorts, like a tag. What may be switched is still decided by device management.
- That the first net takes in everything is our choice, not the maintainer's: whoever connects a device should find it without another step.

### States

| State | Look |
|---|---|
| Works | As in the picture of the cells |
| Not reached | Red, with a sign and "since 14:05" |
| Desired and reported differ | Amber, "should be off, is on" |
| Paused | Pale, "until Sunday" |
| Rule of another system | Dashed line, with the name of the system |

**Never by color alone,** because not everybody can tell red from green. If a whole system cannot be reached, the system is red and its things are pale, so that one cause does not look like forty.

### Where it is changed

In the net, in one of two ways that lead to the same place:

- **Say it.** Below the net is the [line to the AI](0039-a-line-in-every-view.md), and it [knows what is there](0056-automation-beside-devices.md#the-ai-knows-what-is-there) and what is selected: "ten minutes later" is enough.
- **Tap it.** The sentence is the editor. Each part that can be different, such as the time or the lamp, opens its few choices right there. There is no form and no language for rules.

**A proposal is dashed in the net and does nothing until a person saves it.** A proposal can appear while somebody presses a key for something else, so it never takes the focus: the next Tab leads to Save, and Enter alone saves nothing. It never takes the place of something that the person has made and not saved. The model writes proposals. Fixed code checks them and carries them out, without a model.

## What is built

Since 2026-12-31, [`net`](../../views/automation/src/net.rs) is what `show automation` opens. The first version of 2026-12-29, a picture to zoom and to move, is replaced by it. Beside it are two pages: ["Now"](0052-automation.md#the-view-builds-itself) shows how it is in the rooms, and "Things" is the list of all outputs, contacts, sensors and groups.

- **It has all automations that exist:** those that a person makes in it, those of [sensors](0052-automation.md#plug-it-in-it-works), and the [groups](0056-automation-beside-devices.md#groups) that EvolOS watches.
- **What is on the right gets its kind from its name,** by a short list of words such as "lamp" or "heating". Everything else is under "Other".
- **The model gets the open net in words:** what is selected, the things with their room and state, and each automation with its last run. It writes a proposal with three [actions](../../sdk/actions/src/plan.rs). The plainest sentences in English and German work without a model.
- **A single time is an automation too,** such as "in 10 minutes", "tomorrow at 7:00" or "on Monday at 22:00". It stands above the other times, and its sentence begins with "Only". Once it has worked, Automation removes it. What did not work stays and can be tried again. If EvolOS was off at that time, it is red and starts nothing later, because nobody expects it then. This is our choice, not a decision of the maintainer.
- **Sunrise and sunset start an automation too,** also up to three hours before or after them. The place is the city of the time zone, so nobody has to type an address. In Germany that is Berlin, and the sun can rise or set there up to about half an hour earlier or later than at home. The net shows today's time, and [`sun.rs`](../../abilities/time/zones/src/sun.rs) calculates it without the internet. Whoever wants it only once gets the time of that day. Dusk and dawn are other times, so EvolOS asks what is meant. The city of the time zone as the place, the steps and the limit are our choice, not a decision of the maintainer.
- **An automation can also tell the person something,** in place of switching: "When the front door opens, EvolOS tells you." It is the [alert](0052-automation.md#alerts) that sensors and groups use, above every view until the person selects "Got it". It is blue, because nothing is wrong, and what is wrong comes first. A person can add their own words. With a time they have to, because a time alone does not say why, so "Remind me tomorrow at 7:00 to take the bins out" is an automation too. If EvolOS was off at a single time, it tells the person as soon as it runs again. It is late then, but nobody misses it, and it does nothing by surprise. A single one goes once the person has seen it. If the same thing happens several times before, they read the last one. This is our choice, not a decision of the maintainer.
- **A line goes around a room that it does not belong to,** in a bow through the next gap, and lines in the same gap stay apart. Behind the room, it would look as if it began there. If the rooms stand too close together for that, it is straight.
- **At most 16 nets and 200 automations.**
- **Below about 760 pixels,** the net is a list.
- **Not built:** a more exact place for the sun, a sound for what EvolOS tells, floors as a filter, rules of other systems, and nets for other places. If the devices are at an older EvolOS, only the room of a device can bring it into a net by itself.

With 500 devices and 200 automations, a new picture took at most 11 ms on a development PC. It was not tried on a slow PC, and nobody without technical knowledge has tried it yet.

## Alternatives

- **A list of rules, as everywhere.** It stays for small windows, but it does not show what belongs together.
- **An editor in which people draw the connections.** Powerful, and the work that we want to take away.
- **A net that arranges itself with forces.** It looks alive, and looks different every time.
- **Everything on one page.** With a hundred things, nobody can read it.

## Consequences

- The picture of the cells and this net should share their code for nodes, lines and states.
- The work is in [#75](https://github.com/Rothy/EvolOS/issues/75).

## Open

- How a contact can start something at once. Devices do not call EvolOS by themselves today.
- Whether people without technical knowledge understand it. We watch somebody who sees it for the first time.
