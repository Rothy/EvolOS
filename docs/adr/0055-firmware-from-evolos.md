# ADR 0055: EvolOS installs new firmware on devices, never, on request or by itself

- **Status:** Proposed. The choice for each device was decided by the maintainer.
- **Date:** 2026-12-27

## Context

A device can [take a signed firmware and go back](0028-updates-for-devices.md) if it does not work. Until now, only the tool for the cable on a PC could send one. Whoever has twenty devices in a house will not do that twenty times.

The maintainer decided on 2026-12-27 that the management of devices also controls whether a device gets new firmware **never, manually or automatically**.

An update is the most dangerous thing that EvolOS does to a device. A person who chooses "automatically" does not watch, so a bad firmware must not reach every device in the house.

## Decision

**Each device has one of three choices.** EvolOS keeps it, and a [unit](0051-units.md) shares it. The page of the device calls them:

| Choice | What happens |
|---|---|
| Never | EvolOS sends nothing, also not after an order |
| When I say so | EvolOS shows that there is something new, and a person starts it. This is the usual one |
| By itself | EvolOS installs it under the conditions below |

**The firmware comes from the stick of EvolOS.** In the folder `EVOLOS`, there is one file for each kind of chip, such as `ESP32C3.EFW`. It begins with the signed offer that the device gets, and the firmware follows. `cable pack` [writes it](../../embedded/README.md#updates). EvolOS checks the signature and the hash only to find a damaged file early. What counts is the check of the device.

**Only a higher version is offered.** Versions are three numbers, and each of them is compared as a number.

**One device after the other.** The next one gets its turn when the one before runs the new firmware, went back or refused. If a device does not come back within ten minutes, EvolOS says so and does not go on by itself. A person can still start another one.

**By itself means carefully:**

1. It waits until the device is reached and all its outputs are off. An update restarts the device, and nobody wants a pump to stop because of it.
2. One device gets the new version first. The others of the same chip wait until it has run there for an hour.
3. If a device goes back, EvolOS remembers the version, also after a restart, and does not install it by itself on any device with this chip. A person can try it again. If it works then, EvolOS forgets that it had failed.

**The rights stay as they are.** EvolOS needs the right to develop, which a person turns on, and the device has to trust the publisher. Only the cable changes that.

**Only the active manager sends firmware.** If another one takes over during an update, it knows from the shared list which device is trying what, and looks at how it ended.

**The chat only opens the page.** `update kitchen` shows the button and does not press it.

## Alternatives

- **One setting for all devices.** It is simpler, but a light and a heating are not equally important.
- **The device looks for updates itself.** It would need the internet and an address to ask. Then each device would talk to the outside, and it would not work where there is no internet.
- **All devices at once.** It is faster, and one mistake breaks everything at once.
- **Also installing older versions.** This brings back old mistakes. The tool for the cable can still do it on purpose.
- **EvolOS makes a device trust a publisher while pairing.** This would make updates work at once for everybody. But it decides whose programs run in the house. It must not come from any file that lies on the stick, and the person has to be told while they agree. See below.

## Consequences

- A device that was paired by EvolOS alone trusts no publisher yet. Its page then says that it does not trust whoever signed the firmware. For now, connect it to a PC over USB and add the key that `cable pack` shows, with `cable publishers add`.
- EvolOS looks for the files once after it starts. A new file on the stick is noticed after a restart.
- The file with the list of devices has a new form as soon as somebody makes a choice or an update fails. An older EvolOS cannot read it then. In a unit, all managers need this version first.
- An hour does not prove that a firmware is good. It finds what crashes soon or loses the network, and nothing that takes days.
- With only one device of a kind, that device is the one that tries it.

## Open

- **Whose firmware a device trusts after pairing.** This depends on who holds the key for the firmware that we publish, which is [open](0028-updates-for-devices.md#open) too.
- Getting firmware from the internet.
- Building firmware in EvolOS.
- A time of day for updates.
