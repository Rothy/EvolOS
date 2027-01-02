# ADR 0055: EvolOS installs new firmware on devices, never, on request or by itself

- **Status:** Accepted by the maintainer on 2027-01-02. The choice for each device was decided before.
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

**One device after the other.** The next one gets its turn when the one before runs the new firmware, went back or refused. Loading ends after ten minutes without progress, and after an hour in any case, so a device cannot hold up the others. If a device does not come back within ten minutes, EvolOS says so and does not go on by itself. A person can still start another one.

**By itself means carefully:**

1. It waits until the device is reached and all its outputs are off. An update restarts the device, and nobody wants a pump to stop because of it. A device whose functions nobody has accepted yet has to wait, because EvolOS cannot see what is on there. An output that a rule switches on and off counts as off in each pause, because otherwise it would never get an update. EvolOS looks before it begins to send, which takes up to two minutes, and not again before the restart.
2. One device gets the new version first. The others of the same chip wait until it has run there for an hour.
3. If a device goes back, EvolOS remembers the version, also after a restart, and does not install it by itself on any device with this chip. A person can try it again. If it works then, EvolOS forgets that it had failed.

**Each EvolOS signs for its own devices.** The maintainer decided on 2026-12-28 that nobody should have to hold a key for this. So there is no key of the project. While EvolOS pairs a device over the cable, it adds itself to the publishers of the device, and the dialog says so. Before it sends a firmware, it checks the file and signs it. If the device refuses this signature, it gets the one from the file. So devices that trust only a development PC still work.

- The key comes from the private key of this EvolOS, with SHA-256 and a text that is used for nothing else. There is nothing more to keep, and the list on the stick stays as it was.
- In a unit, all managers sign with the key of the one that started it. The devices learn publishers only over the cable, so they would refuse a new one after a takeover. Whoever is removed from the unit still knows the key. That alone is worth nothing: a device takes firmware only from an owner.

**The right to develop is still needed,** and a person turns it on.

**Only the active manager sends firmware.** If another one takes over during an update, it knows from the shared list which device is trying what, and looks at how it ended.

**The chat only opens the page.** `update kitchen` shows the button and does not press it.

## Alternatives

- **One setting for all devices.** It is simpler, but a light and a heating are not equally important.
- **The device looks for updates itself.** It would need the internet and an address to ask. Then each device would talk to the outside, and it would not work where there is no internet.
- **All devices at once.** It is faster, and one mistake breaks everything at once.
- **Also installing older versions.** This brings back old mistakes. The tool for the cable can still do it on purpose.
- **One key of the project that every device trusts.** Somebody would have to hold it, and whoever steals it could change the firmware in every house.
- **No signature, because only an owner with the right can send.** The firmware of the devices would have to change, and a PC with this right could be misled by a changed download again.

## Consequences

- **EvolOS vouches for the files on its stick.** Whoever can write to the stick can give the devices any firmware. They could also change EvolOS itself there, and read its keys.
- A device that was paired before this has to be paired once more over USB. Its page says so.
- A device has room for four publishers. If it is full, it can be paired and used, but it takes no firmware from this EvolOS.
- EvolOS looks for the files once after it starts. A new file on the stick is noticed after a restart.
- The file with the list of devices has a new form as soon as somebody makes a choice or an update fails. An older EvolOS cannot read it then. The copy in a unit always has a new form, because of the key. So all managers of a unit need this version.
- An hour does not prove that a firmware is good. It finds what crashes soon or loses the network, and nothing that takes days.
- With only one device of a kind, that device is the one that tries it.

## Open

- Each version of EvolOS now brings `ESP32C3.EFW` along, for [new helpers](0071-one-helper-for-old-devices.md#making-the-helper). Updates over the network still read the folder on the stick. After an update of EvolOS over the internet, both can differ. They should use the same file.
- Getting firmware from the internet, and how EvolOS checks then where it comes from. The idea for [versions of EvolOS](https://github.com/Rothy/EvolOS/issues/67) could work for it too.
- Building firmware in EvolOS.
- A time of day for updates.
