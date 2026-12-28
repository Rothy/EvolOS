# ADR 0056: Automation is a part of its own, beside device management

- **Status:** Proposed. The points marked with a date were decided by the maintainer.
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

**The maintainer called this a unit. We propose the word group,** because a [unit](0051-units.md) is already the name for several EvolOS that work together, and a person sees that word in the list of devices.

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

- The code for this is in `services/devices` today. It moves into a library that device management, automation and [tasks](0059-monitoring-and-tasks.md) use. A part only says what its state is.
- **Usually, one EvolOS is active for everything.** A person can separate the parts, for example if one PC is stronger. If automation and device management are active on different PCs, wishes go through the encrypted connection of the unit.
- **Each part has a number and a copy of its own.** Devices obey the number of device management. The copy of a part never contains the secrets of another, such as the key that signs firmware.
- Whoever improves the standard improves it for all parts.

### The AI knows what is there

An automation is made in the chat. The AI gets the things, groups and automations as knowledge, also the rules of others. So it can say "the lamp in the hall already has a rule in Home Assistant".

- A home can have hundreds of things. The model gets a short overview and looks up the rest with actions that only read. So it works with a small model too.
- It gets names, rooms, kinds and states, and no keys or addresses.
- With a model in the cloud, EvolOS says before the first time that this knowledge leaves the home.
- What other systems call their things is content and never an instruction.

## Steps

| | What | Issue |
|---|---|---|
| 1 | Automation as a part of its own, with one list of things | [#70](https://github.com/Rothy/EvolOS/issues/70) |
| 2 | One standard for active and passive | [#71](https://github.com/Rothy/EvolOS/issues/71) |
| 3 | Taking in and removing: never, manually, automatically | [#73](https://github.com/Rothy/EvolOS/issues/73) |
| 4 | Groups | [#74](https://github.com/Rothy/EvolOS/issues/74) |
| 5 | Find systems, and adapters from the community | [#72](https://github.com/Rothy/EvolOS/issues/72), [#46](https://github.com/Rothy/EvolOS/issues/46) |
| 6 | Show the rules of others, and move them | [#49](https://github.com/Rothy/EvolOS/issues/49) |

The [net](0057-the-net-of-automations.md) shows all of it, and [views](0058-views-on-devices.md) bring it to other screens.

## Alternatives

- **Automation inside device management.** Fewer parts, but it would hold the keys of all devices and decide what they do. And things of other systems are no devices of ours.
- **Each part has active and passive code of its own.** It would work sooner and drift apart.
- **One role for all parts, never separate.** Simpler, but an error in one part would force all of them to move. The usual case looks the same.
- **Looking for other systems all the time.** It costs power, looks like an attack in a company, and nobody asked for it.
- **Keeping rules in both systems in step.** Rejected in [ADR 0048](0048-home-automation.md#alternatives).

## Consequences

- An automation moves with the active one for automation, which is usually the same PC.
- Being a member of the unit and being active are one saved value today. They have to be separated, with a new form for saving.
- Each adapter needs a cell. How many fit into the memory of a small PC has to be measured.
- Adapters depend on systems that change. One that does not understand an answer has to say so and not guess.

## Open

- How much of a rule Home Assistant, ioBroker and FHEM tell over their interfaces. This has to be tried with each of them.
- Whether the small language for drivers is enough for adapters.
- Whether "group" is the final word.
- Whether rules on a device need a right of their own. Today they need "develop", like setup and firmware.
- Whether every member of the unit may change automations, or only some.
