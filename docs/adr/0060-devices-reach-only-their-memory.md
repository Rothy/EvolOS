# ADR 0060: A device reaches only the memory of its driver

- **Status:** Accepted by the maintainer on 2026-12-28, for [#2](https://github.com/Rothy/EvolOS/issues/2)
- **Date:** 2026-12-28

## Context

A driver runs in its own cell and reaches only its own memory. Its device does not know this limit: a USB controller, a disk or a network card reads and writes memory on its own, at any address the driver tells it. Whoever takes over such a driver reaches everything.

PCs have a unit for this between the devices and the memory, the IOMMU. Intel calls it VT-d, AMD calls it AMD-Vi. Per device, it looks up in a table which memory may be reached.

## Decision

### Who does what

| Part | Task |
|---|---|
| **Boot loader** | Finds the units, checks everything, switches them on before the first cell starts. If something is unexpected, it stays without them and says so |
| **Kernel** | Keeps the tables, because whoever writes them reaches all memory. It has one new call |
| **Manager** | Decides which cell gets which devices, as before |
| **Drivers** | Notice nothing. The addresses stay the same |

**The new call** makes an authority for memory that belongs to certain devices, `(dma, devices, count)`. Only the manager has the general one it starts from. Memory that a driver creates with its own authority is what its devices reach, and nothing else. A driver cannot add devices.

**A device without a driver reaches nothing.** This is the state after the start, not something that has to be set.

### When a driver ends

The memory leaves the tables, the unit confirms that nothing is under way any more, and only then the memory is used again. Until now it stayed reserved forever. If the unit does not confirm, it still does.

The new driver gets new tables, and its devices move over. A device that is still busy with work for the old driver can then write only into nothing or into the memory of its new driver, until that one resets it.

### Interrupts

A device raises an interrupt by writing to a special address, which the tables for memory do not cover. EvolOS uses no interrupts of devices, but such a write could look like an error of the processor and stop the PC. Units that can check interrupts therefore get an empty list: none pass. The others cannot prevent it, and the log says so.

### Memory of the firmware

The firmware can name memory that a device needs even without a driver, such as the picture of a graphics unit or USB keyboards in the setup of the PC.

- The device keeps reaching this memory until it gets a driver.
- **A driver never gets it.** It could change memory of the firmware otherwise.
- If a graphics unit from Intel has no such memory on the list, EvolOS stays without the limit. The screen could go dark, and nobody would know why.

### PCs that cannot do it

Without VT-d, or with VT-d off in the firmware, everything works as before. The list of the hardware says that devices can reach all memory and why, and so does the list of rights of each driver. EvolOS never claims a limit that is not there. Building a driver for a PCI device is possible without it too, after a hint ([ADR 0069](0069-drivers-for-pci-without-vt-d.md)).

The PC stays without the limit if one unit does not offer what is needed: a queue for commands, tables with three or four levels, registers where they belong. **All units or none,** so that nobody has to ask which device is covered.

### Faults

An attempt to reach other memory goes to the log, with the device and the address, once per device and direction. It is looked for once a second, without an interrupt. After a crash of a driver, one such line is normal: the device was still busy, and its old memory is closed.

## Alternatives

- **The tables in a cell of their own.** The kernel stays smaller. But this cell could give any device all memory, so it would have to be trusted like the kernel, and the kernel could no longer promise that freed memory is free.
- **Another address for the device than for the PC.** It hides where memory lies. It needs one more list of addresses in the kernel and gains little, as the limit is the same.
- **Leave firmware memory out.** Simpler, but the screen of many PCs would go dark.
- **Give a driver the firmware memory of its device too.** Other systems do so. A taken-over USB driver could then write into it.
- **Refuse to start without an IOMMU.** Honest, but many PCs have it switched off, and people would lose their EvolOS with an update.
- **AMD first.** The PCs we test with are from Intel. The kernel only knows "these devices, this memory", so AMD-Vi can follow behind the same four functions.

## Consequences

- A taken-over driver for USB, disks or network reaches the memory of its own devices and no longer everything, on PCs with VT-d.
- Creating and giving back such memory takes a little longer, as the unit has to confirm it.
- Whoever is told that the limit is missing can often switch VT-d on in the firmware. The other way round, switching it off there is the way out if a PC has trouble with it.
- **It stays a limit for devices, not for everything around them:**
  - Until EvolOS switches VT-d on during the start, devices reach all memory, unless the firmware prevents it.
  - In a virtual machine, a virtual device obeys the limit only if the host makes it do so.
  - A device that gives itself out as another one gets the memory of that one. Preventing this needs the settings of the bridges between them.
  - Devices behind one bridge could talk to each other without passing the unit.
  - Devices behind an old bridge for PCI share one name. EvolOS gives them nothing, so they do not work.
  - The memory inside the PC that the firmware names is still reached by devices without a driver.

## Open

- Tried only in QEMU. The first start on a real PC has to show whether the screen, USB, disk and network go on.
- QEMU lets interrupts of the old kind pass, although the specification says that they are blocked. So only the new kind is tested.
- AMD-Vi.
- Drivers from the shared list for devices on PCI. With this limit it can be the next step, but not on PCs without it. [ADR 0065](0065-own-drivers-for-pci-devices.md) begins with drivers that a person has built.
