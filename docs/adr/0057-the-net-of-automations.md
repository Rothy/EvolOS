# ADR 0057: Automations are shown as a net

- **Status:** Accepted by the maintainer on 2026-12-28. A [first version](#what-is-built) is built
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

**A proposal is dashed in the net and does nothing until a person saves it.** The model writes proposals. Fixed code checks them and carries them out, without a model.

## What is built

Since 2026-12-29, [`net`](../../views/automation/src/net.rs) shows the net in the view of Automation, behind the button "Show the net".

- **It has only the automations that exist,** which are those of [sensors](0052-automation.md#plug-it-in-it-works). The parts for clock times, sun, events, tasks and the rules of other systems are there and tested with invented automations, but nothing fills them yet.
- **In the whole net, each room can be read alone.** A start or a person that belongs to several rooms stands in each of them. Beside one selected thing, a start is there once.
- **A room is what opens.** From far away, it shows its name, how many things it has and what is wrong. If the whole net can be read at once, all rooms are open from the beginning.
- **Not built:** the line to the AI that knows what is selected, and a proposal in the net.

Placing 1000 things in 125 rooms took about 10 ms on a development PC, and drawing them about 50 ms. With 300 things, all names of the rooms can be read on a usual screen, and with 1000 only in small letters. It was not tried on a slow PC.

## Alternatives

- **A list of rules, as everywhere.** It stays for small windows, but it does not show what belongs together.
- **An editor in which people draw the connections.** Powerful, and the work that we want to take away.
- **A net that arranges itself with forces.** It looks alive, and looks different every time.
- **Everything on one page.** With a hundred things, nobody can read it.

## Consequences

- The picture of the cells and this net should share their code for nodes, lines and states.
- The elements need zooming and moving with mouse, keys and later touch.

- The work is in [#75](https://github.com/Rothy/EvolOS/issues/75).

## Open

- From how many things on the whole net becomes too slow or unreadable. We try it with 50, 300 and 1000.
- Whether people without technical knowledge understand it. We watch somebody who sees it for the first time.
