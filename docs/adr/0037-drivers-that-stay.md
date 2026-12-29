# ADR 0037: A driver that works stays with its device

- **Status:** Accepted
- **Date:** 2026-12-27
- **Builds on:** [ADR 0033](0033-drivers-built-on-evolos.md), [ADR 0034](0034-views-that-stay.md), [ADR 0035](0035-workshop-for-drivers.md)

## Context

A driver from the [workshop](0035-workshop-for-drivers.md) was gone when the PC was switched off. Two decisions disagreed about keeping it. ADR 0035 wanted the signed lists first. ADR 0033 says that a driver built on this PC only needs the approval of its person.

## Decision

**ADR 0033 counts.** A signature tells who a driver of somebody else is from. For their own driver, the person has read the program, tried it and said that it works. Nobody else could add anything by signing it.

**"It works" keeps the driver.** From then on it is on the stick and starts with its device, also after a restart, in another port or at another PC with the same stick. There is no second question.

**Each kept driver has a cell of its own,** up to four at the same time. The cells differ from the one of the workshop only in their number: no files, no network, no service for EvolOS, and exactly one USB device on loan. With more devices, the next driver waits until a cell is free.

**The working version stays until a person confirms the new one.** *Build again* begins in the workshop, and the old driver goes on. Only during a try, the new one has the device. If the new one does not work, or if the person gives up, the old one takes the device again.

**A driver that crashes waits for the person.** It would probably crash again, and each start resets the device. *Start again* is next to it.

**The person removes a driver under [Hardware](0072-hardware-and-devices.md),** also when the device is not there. EvolOS ends it and deletes it from the stick.

**It is saved like a view,** as a text in one of the 32 places of `VIEWS.DAT`. The first line says the version. Then come the name, the ids, the documents, the description and the program, so the driver can still be shared later. A driver never makes room for a view, and only the person can remove it.

**EvolOS recognizes damage, but no intention.** The checksum of the place finds a file that broke. Whoever can write the stick on purpose can also change the program, but they could replace all of EvolOS just as well, and a key on the same stick would not stop them. What is left is the cell, which gives any program only the one device.

## Alternatives

- **Signing with a key of this PC.** It would be on the same stick as the driver and protect nothing.
- **Asking at each start.** Nobody reads the same question every day.
- **Starting a crashed driver again at once,** as EvolOS does with its own cells. Those were tested by many people, this one by one person.
- **A file for the drivers alone.** More room on the stick and more code in `storage`, for the same two halves with a checksum.

## Consequences

- A kept driver cannot give EvolOS a keyboard, a mouse or a disk yet. It could press the keys that agree to the next step, so this needs a decision of its own.
- After a restart, the workshop is empty. *Build again* starts at the sources and not with the kept program.
- A device is known by its vendor and product numbers. Two different devices with the same numbers get the same driver.
- Drivers of others come from a [signed list](0054-drivers-from-a-signed-list.md) and are kept the same way.
