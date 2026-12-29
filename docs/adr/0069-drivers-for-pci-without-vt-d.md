# ADR 0069: A driver for almost every PCI device, and VT-d is only a hint

- **Status:** Accepted for the hint instead of the condition, decided by the maintainer on 2026-12-29. Proposed for the list of what is not offered
- **Date:** 2026-12-29
- **Changes:** [ADR 0065](0065-own-drivers-for-pci-devices.md), sections "Only with VT-d" and "Which devices are offered"
- **Builds on:** [ADR 0060](0060-devices-reach-only-their-memory.md)

## Context

ADR 0065 offered a driver for a PCI device only if VT-d limits the device, and only for a short list of kinds. On a real PC, that left most of the list "No driver yet" without a button. The maintainer decided:

> "Und Ja sicherheit geht vor, aber wir können nicht irgendwelche Soezialfälle als Voraussetzung nehmen, dass wir Treiber entickeln können. VT-d scheint ja was zu helfen, aber es ist ein Hinweis dass man es machen sollte und sollte aber nicht blocken. Und warum gehen jetzt nicht einfach alle Geräte?"

In English: safety comes first, but special cases cannot be a condition for developing drivers. VT-d helps, so it is a hint that one should turn it on, and it should not block. And why do not simply all devices work?

## Decision

**A missing limit blocks nothing.** Without VT-d, with VT-d off, or on a PC with a processor from AMD, a person can build, try, keep, start and share a driver for a PCI device. The page with the yes says that a mistake in the driver can reach all memory, and that VT-d makes it safer. There is no second question. The model and the reviewer learn it too, and the reviewer has to refuse a program that sends the device to memory that it did not take.

The sentence names only Intel VT-d. EvolOS does not know AMD-Vi yet, so turning it on would change nothing today.

**Every kind is offered, except those that could take more along than themselves.** ADR 0065 listed what is allowed. Now the list says what is not, with a reason for each. A device that does not say what it is gets a button as well.

| Not offered | Why |
|---|---|
| Everything that EvolOS drives | Two drivers for one device disturb each other |
| Disks, their controllers and card readers | One wrong command costs all files, and a small PC can have its disk behind a card reader |
| The graphics with the picture | The screen shows the questions of EvolOS. Another graphics is offered |
| SMBus and IPMI | They reach the memory modules, the voltages and the fans |
| On Intel: the chip with the firmware, the management engine, the limits for power and temperature. On AMD: the security processor | A mistake can keep the PC from starting |
| Bridges, memory and timers of the board | They need no driver |
| A device without an address from the firmware | EvolOS assigns none yet |
| A device whose registers share a page of memory with one of those above | A cell gets only whole pages, and it would reach the other one too |

Two small devices that are both offered may share a page. The cell with the program then limits it to the bytes of its own device.

**I/O ports work too.** A device whose registers are only there gets the same functions, and the cell limits the program to the ports of this device.

**Large ranges are cut at 16 MiB** instead of refused. The registers are at the beginning in most devices.

### What still holds without VT-d

- The program reaches only the registers of its device, and only memory that the manager gave it. It cannot change where the device is or what it may do.
- The device reaches memory only while its driver runs. It gets a reset before and after, if it knows one.

### What nothing can check

**The program can send its device to any address.** The addresses go into registers, or into lists in memory that the device reads by itself, and each device has its own form for them. The cell cannot know which number is an address. Only VT-d can refuse one. Without it, the rules for the model and the reviewer are all there is.

**Memory for the device stays reserved** after each try, at most 1 MiB, until the PC starts again. Without VT-d, nobody can confirm that the device is done with it.

## Alternatives

- **A second question without VT-d.** It asks for a judgment that few people can make, and the maintainer wants a hint.
- **A choice in the settings.** It would be one more special case before the first driver.
- **Really all devices.** A wrong command to a disk costs all files, and a wrong voltage costs the PC. Neither can be taken back.

## Consequences

- More devices have a button than a model can write a working driver for. Wi-Fi, Bluetooth on PCI and most graphics need firmware that no program can bring, and a Wi-Fi card with such a driver cannot join a network. The model knows these limits and has to say in its question what is not possible.
- The kernel did not change. The [interface between the cells](../../sdk/protocol/src/lib.rs) has version 8.
- Tried only in QEMU: a network card on a PC without VT-d, from the hint to going online, and a serial port that has only I/O ports. ADR 0065 stays tested with VT-d. Nobody tried it on a real PC.

## Open

- AMD-Vi, so that PCs with a processor from AMD get the limit too.
- Addresses for devices that the firmware left without one.
- A program gets one range of registers. A device that needs two cannot work yet.
