# ADR 0054: Drivers from a signed list

- **Status:** Accepted
- **Date:** 2026-12-27
- **Builds on:** [ADR 0017](0017-drivers-from-the-internet.md), [ADR 0037](0037-drivers-that-stay.md), [ADR 0038](0038-shared-drivers.md), [ADR 0049](0049-updates.md)

## Context

A person can build a driver for a USB device, keep it and share it. After the pull request it lay in `drivers/usb` and helped nobody, because nothing loaded it. [ADR 0017](0017-drivers-from-the-internet.md) decided how drivers come from the internet, and [ADR 0049](0049-updates.md) built signatures, lists and loading for EvolOS itself.

## Decision

**Only drivers that are programs for one USB device.** Such a program runs in a cell that has this device on loan and nothing else, so it cannot reach memory through the device. Drivers in Rust are part of EvolOS and come with its updates.

**One list, signed like a version, but for drivers only.** The maintainer signs it with the key that already signs versions. The signature has a purpose of its own, `evolos-drivers`, so a signature for a version never counts for drivers, and the other way round. A build without a key loads no drivers and shows no button for it.

**The list says what the person has to know.** It has a number that only grows and the publisher. For each driver it has the name, version, device, rights, the interface it needs, the version of EvolOS it was tested with, and the size and SHA-256 of the program.

**The manager checks everything itself.** `updates` loads the list and the program and decides nothing. The manager checks the signature, the number, the size and the SHA-256. It gives the chat only a program that fits. Setup saves the highest number, so an older list is refused after a restart too.

**It begins at the device.** A USB device without a driver has **Look for a driver** next to **Build a driver**. If the list has one, the question names the device, the driver, the publisher, what it may use and who tested it. Enter alone says no.

**EvolOS never loads a driver unasked.** With automatic updates it looks for one when a person opens the list of the devices, and only shows that there is one. With "Manual" and "Off" it looks only when a person presses the button.

**GitHub does not learn the device.** EvolOS always loads the whole list and looks for the device itself. GitHub sees a request for a program only after a yes.

**After the yes it is a kept driver.** It starts at once, stays on the stick, works without a network and is removed like one that the person built. EvolOS remembers the publisher and the version with it, and does not offer to share it.

**The list and the programs lie in one release on GitHub** with the fixed tag `drivers`, apart from the versions. [`drivers.py`](../../tools/drivers.py) makes the list from the folders in `drivers/usb` and signs it on the PC of the maintainer, see [Publish a version](../release.md#drivers).

## Alternatives

- **The drivers inside each version of EvolOS.** Needs no list. But everybody would get every driver, and a new one would wait for the next version.
- **A new cell for loading.** `updates` already reaches GitHub, holds no secret and decides nothing. A second cell would have the same rights.
- **Asking the server for one device.** The answer would be shorter, but the server would learn what is plugged in.
- **Checking a kept driver against the newest list at each start.** It would take back a bad driver sooner. But EvolOS would have to ask GitHub at each start, and a device would stop because a server says so.
- **Loading it without a question if a person tested it.** One person with one device is not enough to decide for everybody.

## Consequences

- Drivers can reach people without a new version and without writing the stick again.
- A program can still harm its own device. Reading it before the merge is the only protection, and the question names the publisher for this reason.
- A driver in the list needs a person who reads and signs. One maintainer does that alone until there are three.
- A driver that is taken back stays on the PCs that already have it.
- A device is known by its vendor and product numbers, so only one driver in the list can be for it.

## Open

- **Other publishers.** The list names its publisher, but EvolOS trusts only the keys it was built with. Choosing whom else to trust, as ADR 0017 wants it, is not built.
- **Newer versions.** EvolOS does not say that a kept driver has a newer one. A person removes it and loads it again.
- **Many drivers.** The list has at most 16 KiB, which is enough for about 60 drivers.
