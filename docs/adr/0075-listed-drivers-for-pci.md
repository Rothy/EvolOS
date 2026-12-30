# ADR 0075: Drivers for devices inside the PC come from the signed list too

- **Status:** Accepted. The maintainer asked for it on 2026-12-30
- **Date:** 2026-12-30
- **Changes:** [ADR 0054](0054-drivers-from-a-signed-list.md), section "Only drivers that are programs for one USB device"
- **Builds on:** [ADR 0065](0065-own-drivers-for-pci-devices.md), [ADR 0069](0069-drivers-for-pci-without-vt-d.md)

## Context

The maintainer had EvolOS build a driver for the sound of a real PC and shared it. Then they asked:

> "Also ein anderer User würde das jetzt finden und könnte es nachinstallieren, anstatt zu coden, wenn gewünscht?"

In English: so another user would find it now and could install it instead of coding, if they want? The answer was no. A person could build and share a driver for a PCI device, but the signed list had only drivers for USB, so nobody else could load it.

## Decision

**The list has a line for each bus.** `pci 8086:a2f0` stands where `usb 08e6:4433` stands for a USB device. The same numbers can mean another device on the other bus, so a driver counts only for the bus that the list names.

**The bus decides the rights.** A driver for USB has exactly `device`. One for PCI has exactly `device` and `device-memory`, because such a device writes its answers into memory. EvolOS loads no driver that asks for more, for less or for both buses at once. It is the same that a driver from the workshop gets.

**The person agrees to the same as in the workshop.** Without a limit by VT-d, the question says that a mistake in the driver can reach all memory, and that VT-d makes it safer. For a network card it says that this PC is then connected through this driver. Nothing is blocked, as ADR 0069 decided.

**Everything else stays as for USB:** the signature, the number that only grows, the yes, the start at once, the newer version and the way back.

**The report names the version that the driver was used with.** Until now, it named the version that runs when the person shares it. After an update in between, that was wrong. EvolOS now keeps the version with the driver.

**One line that EvolOS does not know spoils only its own entry.** A driver for a bus that comes later cannot be loaded, and the others can.

## Alternatives

- **A second list for PCI.** Older versions could go on reading the first one. But no list was published yet, so nobody loses anything, and one list has one number and one signature.
- **Only with VT-d.** ADR 0069 decided against it for drivers from the workshop. These here were read by a maintainer as well.

## Consequences

- EvolOS up to 0.8.0 refuses a list with a driver for PCI as a whole and says that a newer version may be able to read it.
- A maintainer who merges a driver for PCI has to read more carefully. Without VT-d, a wrong address reaches all memory, and no test shows it.
- A network card from the list connects the PC only after a restart, like one from the workshop.
- Tried only in QEMU, with a serial port on a card. Nobody loaded a driver for PCI from the list on a real PC, and no list is published yet.
