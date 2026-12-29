# ADR 0065: A person can have a driver built for a PCI device, if VT-d limits the device

- **Status:** Proposed. The maintainer asked for drivers for PCI devices on 2026-12-28
- **Date:** 2026-12-29
- **Changed by:** [ADR 0069](0069-drivers-for-pci-without-vt-d.md). VT-d is no longer a condition, and more kinds of devices are offered
- **Builds on:** [ADR 0037](0037-drivers-that-stay.md), [ADR 0060](0060-devices-reach-only-their-memory.md), [ADR 0062](0062-reviewer-for-drivers.md), [ADR 0064](0064-several-lines-at-once.md)

## Context

The workshop built drivers only for USB devices. The maintainer looked at the list of their hardware and found one device with a button:

> "Also ich kann nun nur für ein Gerät, also Bluetooth einen treiber bauen, warum die anderen nicvht?"

In English: why can I build a driver for one device only and not for the others? The others are PCI devices. A USB device sends its data through the USB driver of EvolOS, which checks each request. A PCI device reads and writes memory on its own. Without a limit, a program could make its device overwrite the kernel. Since ADR 0060 there is a limit on PCs with VT-d.

## Decision

**The way is the same as for USB:** one question, one yes, a reviewer, and then the driver runs. The person sees no difference, except that the list of the hardware has more buttons.

**Only with VT-d** (until [ADR 0069](0069-drivers-for-pci-without-vt-d.md)). If VT-d does not limit the devices, no PCI device is offered, and the page of the hardware says in one sentence what to do about it. The manager checks this and not the page, so nothing else can ask for it.

### What the program gets

| Gets | How |
|---|---|
| The registers of this one device | The first memory range of the device that works, and not one byte of another device. If two devices share a page of memory, neither is offered |
| Memory for the device | Up to 1 MiB, which only this program and this device reach. VT-d refuses everything else, and the kernel writes it to the log |
| Time and a log | As for USB |
| The network, only for a network card | See [below](#a-network-card-serves-the-network) |

The functions for the device are `registers` and `memory`, which drivers in this repository use already, so a program from a person can become a driver here without a change. Only `network` is new.

**It cannot write the configuration of the device,** not even through functions with a name. The manager does what is needed before the program starts: it wakes the device, restores its addresses and lets it reach memory. What a program cannot ask for, no reviewer has to find.

**It gets no interrupt.** The program looks at its device every 5 milliseconds, like all drivers of EvolOS. The kernel lets no interrupts of devices pass (ADR 0060), and to change that for one kind of driver would make the kernel larger for little. A network card is slower this way, and nothing is lost as long as its ring has room for 5 milliseconds.

### How the device comes back

When the driver is stopped or removed, the manager first takes the way to the memory from the device and switches its registers off. Then the cell ends. After a crash the cell is gone already, and the manager does the same right after it. In both cases the memory is used again only after VT-d confirmed that nothing is under way.

If the device knows a reset, it gets one, and the next driver waits until it is over. A device without a reset keeps its last state, but reaches nothing. The next driver has to reset it through its registers, which the rules for the model ask for.

### Which devices are offered

[ADR 0069](0069-drivers-for-pci-without-vt-d.md) replaced this list.

| Offered | Not offered |
|---|---|
| Network cards with a cable | Wi-Fi and Bluetooth: they need firmware, which no program can bring, and they send by radio |
| Sound and video capture | Disks and card readers: they hold the data of the person |
| Serial and parallel ports, modems | Graphics, because the screen shows the questions of EvolOS |
| | USB controllers, bridges, memory and the bus for sensors and voltages (SMBus) |
| | The chip with the firmware of the PC and the management engine |
| | Everything that has a driver, and everything that does not say what it is |

This is a list of what is allowed. A kind that nobody thought of is not on it.

### A network card serves the network

A text on a page proves that a driver works, but it is of no use to the person. So a network card with a driver of its own can bring EvolOS online, through the same interface that the network cards of EvolOS use.

- **Only after "Yes, it works".** During the try, what arrives goes nowhere, and there is nothing to send. The program shows with its log that the card works.
- **From the next start of the PC on.** Until then, the driver goes on in the cell of its try, which has no way to the network.
- **As one more line.** Other cards go on ([ADR 0064](0064-several-lines-at-once.md)). The network prefers those with a driver of EvolOS, because a program that looks at its card every 5 milliseconds is slower than the cable. So its line has no speed for the network, and the program cannot claim one.
- **After a crash it waits for the person,** like every kept driver ([ADR 0037](0037-drivers-that-stay.md)). Until then, its line is missing.
- **Only network cards.** The manager looks at the kind of the device, not at what the program says about it. No other program gets the functions, and none can offer a keyboard or a disk.

The driver of a network card sees everything that goes through it, and can change or drop it. That is true for every network card and every router. What EvolOS encrypts stays safe, and a wrong certificate ends the connection.

A model from the network has to write the driver, so **the first network card of a PC cannot come from the workshop.** The person needs another card or adapter for the time of building. Afterwards the PC goes online without it.

### What no lock can know

VT-d limits which memory the device reaches. It does not know what a register means. **Only the reviewer and the rules for the model stand between a wrong register and the hardware**, where the device has registers for:

- its permanent memory, such as the one with the address of a network card
- its own firmware
- voltages, clocks and the strength of its outputs

A mistake there can break the device for good. The question to the person says so before the yes. For the kinds of devices above, this is a card that can be replaced and not the PC, unless it is soldered to the board.

**VT-d also has limits of its own,** as ADR 0060 says. Two devices behind the same switch for PCI Express can talk to each other without passing it. A device behind an old bridge for PCI gets no memory at all, so its driver does not work.

### Keeping and sharing

A driver that works is kept and starts with its device. A driver for USB and one for PCI can have the same numbers for manufacturer and product, so the bus now belongs to the identity of a device everywhere. Sharing makes the same pull request, with `bus = "pci"` in `driver.toml` and the folder `drivers/pci`. The build does not compile such a driver in, as with those for USB.

## Alternatives

- **PCI devices also without VT-d, after a warning.** Nobody can judge the warning, and a wrong address would change files or the kernel without a trace. Most PCs only need a switch in their firmware.
- **All kinds of devices, and the reviewer decides.** A model can overlook something. A wrong command to a disk costs all files.
- **Named safe functions for the configuration.** So far no device needed one after the manager prepared it. One can follow with the first device that does.
- **Interrupts for these drivers.** See above.
- **New functions `pci.*`.** They would do the same as `registers` and `memory` under another name.

## Consequences

- The kernel did not change. The manager grew by one file for lending.
- An older EvolOS cannot read a kept driver for PCI. It leaves the file alone.
- Tried only in QEMU, with a network card that EvolOS has no driver for (`rtl8139`) and answers that we wrote. Its first program sent the card to memory that is not its own. VT-d refused, the program saw wrong data, and the model corrected it. After that, a PC with this card alone went online with the kept driver, also after the cell of the network and the one of the driver started again.
- No real model wrote a driver for a PCI device yet, and nobody tried one on a real PC.

## Open

- The [signed list](0054-drivers-from-a-signed-list.md) has only drivers for USB. A shared one for PCI lies in the repository, but nobody can load it from the list yet.
- PCs with a processor from AMD, because EvolOS does not know AMD-Vi yet.
- A kept driver for a network card works only after a restart. To hand it over at once, the cell of the try would need a way to the network.
- Sound needs a way from a driver to the programs that play something.
