# ADR 0048: EvolOS is the center of the home and connects the others

- **Status:** Accepted. [ADR 0052](0052-automation.md) replaces how rules and dashboards are made, and comes first. [ADR 0056](0056-automation-beside-devices.md) proposes one cell for each adapter and choices for taking things in. What is called a dashboard here is a [view](0058-views-on-devices.md)
- **Date:** 2026-12-27

## Context

[ADR 0029](0029-evolos-embedded.md) left home automation for later. Since then, devices [run rules](0046-desired-and-reported.md) by themselves, and EvolOS manages them. Many homes already have a center such as Home Assistant, ioBroker or FHEM, with hundreds of devices and rules in it.

If two centers have rules, nobody sees in one place why a light is on. Copying rules from one to the other does not help: both can change them, and they drift apart. And building a dashboard is tedious in all of them.

## Decision

The maintainer decided on 2026-12-27:

- **EvolOS connects the other centers, not the other way round:** Home Assistant, ioBroker, FHEM and whatever follows. They bring in the devices that EvolOS cannot reach itself. In the long run, a home should be able to do without them.
- **The lowest level always works.** Devices talk directly to each other where a rule needs it, normally over IPv6 in the network that is there. A light switch must not depend on EvolOS, another center or the internet.
- **There is one reality for rules,** not one in each center.
- **Rules use the desired and the reported state,** so they can do more than switch on and off.
- **The AI builds rules and dashboards** in a conversation. It asks and proposes, a person agrees.

The rest of this record says how.

### One list of things

**A thing is what a person would name:** a lamp, a window contact, a temperature. It has a name, a room, a kind, a reported state and, if it can be switched, a desired one. It does not matter whether it comes from a device with EvolOS Embedded or from another center.

**Each center is an adapter.** Its names and types stay inside the adapter, so it can go without changing a rule or a view. All of them answer over HTTP, so an adapter only turns wishes into requests and answers into things:

| Center | Reading | Switching | Way in |
|---|---|---|---|
| [Home Assistant](https://contributors.home-assistant.io/core/internals/rest-api/) | `/api/states` | `/api/services` | A token that a person makes there |
| [ioBroker](https://github.com/ioBroker/ioBroker.rest-api) | The adapter `rest-api` | The same | Open, or name and password |
| [FHEM](https://fhem.de/commandref.html) | `jsonlist2` | `set` | Open, or name and password, and a token against foreign websites |

**A center reports, EvolOS believes only that.** After a wish, EvolOS reads the thing again. If it does not become what was desired, EvolOS says so and does not show the wish as the truth.

**A cell of its own, `home`, talks to them.** It has no rights. The cell `network` lets it reach only addresses at home that a person named. What another center sends is data and never an instruction, also for the model.

**The way in stays in [`keys.kdbx`](0025-models-in-the-cloud-and-keys.md).** The address of an entry names the center. `keys` gives the password only to `home` and only for this address. The chat and the model never see it.

**A person connects a center once and chooses what EvolOS may do there:** only observe, or also control. Locks, doors, alarms, motors and heaters ask each time.

### One rule, one place

**A rule exists only in EvolOS.** EvolOS decides where it runs: on a device if possible, otherwise on the PC.

**Another center gives facts and carries out wishes, but decides nothing.** A fact, such as "somebody is at home", is valid for a limited time, and each rule says what holds without it.

**Each output has one owner.** A wish from elsewhere has a sender and an end, so it cannot stop a rule without anybody noticing.

**What another center automates already is shown as foreign.** EvolOS warns if two sides switch the same thing. The AI can translate one automation at a time. After a person agreed, the old one is switched off there, not kept in step.

### The AI builds a rule

1. **It asks** what is missing: which lamp, for how long, what if the sensor fails.
2. **It proposes** the rule as data, in one plain sentence.
3. **Fixed code checks it:** only known things, a safe state, a longest time for whatever can do harm, no second owner.
4. **EvolOS plays it through** with the code that the device runs, and shows what happens when.
5. **A person agrees.** The AI never activates a rule itself.

A rule can say how success is recognized: "pump on, and water flows within ten seconds, otherwise off and tell me". It is a mode of the chat with only the actions it needs. A small model fills in prepared rules, a larger one builds freely.

### The AI builds a dashboard

**A dashboard is a [view](0026-views-in-parts.md) with the ability `home`.** So it is built, changed, [kept in the menu](0034-views-that-stay.md) and shared like every other one. Somebody says "show me the ground floor and whether a window is open", and the model writes the view.

- The model gets the names, rooms and kinds of the things, and no keys and no addresses.
- A view can only show and switch the things that it names, and a person sees these before it opens the first time.
- **Without a model there is one already:** all things by room, with what needs attention at the top.

### If the Wi-Fi fails

**Devices keep together in an emergency network.** One of them opens a normal Wi-Fi, in an order that was set before. Its name and password are random for each home and handed out while pairing. The connections inside stay the same. EvolOS regularly tries whether this way works and shows it.

## Steps

| | What | Issue |
|---|---|---|
| 1 | Connect Home Assistant, ioBroker and FHEM: see and switch their things | [#46](https://github.com/Rothy/EvolOS/issues/46) |
| 2 | Rules on a device, built in the chat | [#47](https://github.com/Rothy/EvolOS/issues/47) |
| 3 | Dashboards from a sentence | [#48](https://github.com/Rothy/EvolOS/issues/48) |
| 4 | Devices talk directly to each other | [#39](https://github.com/Rothy/EvolOS/issues/39) |
| 5 | Rules with facts and wishes of other centers, and taking over their automations | [#49](https://github.com/Rothy/EvolOS/issues/49) |
| 6 | Emergency network | [#50](https://github.com/Rothy/EvolOS/issues/50) |
| 7 | Reach devices without another center: ESPHome, Matter, Zigbee, MQTT | [#51](https://github.com/Rothy/EvolOS/issues/51) |
| 8 | Use the home from a phone | [#52](https://github.com/Rothy/EvolOS/issues/52) |

## Alternatives

- **EvolOS as an integration in Home Assistant.** Easier to begin with, because the interface and the devices are there. But the rules and dashboards would live there, and other centers would need the same again.
- **Rules on both sides, kept in step.** Languages for rules that do not fit each other, and two places that can change them.
- **Only MQTT.** All centers speak it. But it needs a server in between and a setup for each thing in the other center.
- **A separate AI agent for rules.** It would be a second one with its own knowledge and rights. A mode of the chat does the same with fewer parts.
- **ESP-NOW as the emergency network.** It needs no access point, but only chips of Espressif speak it.
- **A mesh.** It reaches further, but we found no support for it in the library for the radio that we use. Thread offers it on other chips.

## Consequences

- EvolOS replaces the automations and dashboards of other centers. Their many integrations stay needed for a long time.
- Rules that need another center stop, or go on without its facts, while the PC with EvolOS is off. Rules between devices do not.
- A home needs a center that runs for months. EvolOS is a prototype and cannot do that yet.
- Connections to other centers are not encrypted in the home network. Whoever listens there can read the way in. The question before connecting says so.
- Very complex automations stay where they are, and EvolOS only shows them.

## Open

- How far the emergency network reaches, how long the change takes, and whether its members reach each other. This has to be measured with real devices.
- How a phone signs in, see [#52](https://github.com/Rothy/EvolOS/issues/52).
- Where history is kept and how somebody is notified.
