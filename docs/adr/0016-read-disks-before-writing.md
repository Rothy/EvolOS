# ADR 0016: Read disks long before writing to them

- **Status:** Accepted
- **Date:** 2026-12-24

## Context

EvolOS should be able to live on the disk of a PC one day. The first step is a driver for NVMe, the way most SSDs of the last years are connected. These disks hold the data of people who only want to try EvolOS from a stick. A mistake there cannot be undone.

## Decision

**The driver has no command to write.** It is not switched off, it does not exist in the code. A wish to write is answered with an error before anything reaches the disk. A test compares all commands with a fixed list, and the boot test compares two whole disks before and after.

**Writing comes with the installation,** in a step of its own, and only after a person has confirmed the disk at the PC.

**The storage cell describes the disks.** It reads the partition table, GPT or MBR, and the list of the hardware shows size and kinds of partitions. So the driver knows no partitions, and every disk driver gets this for free.

**Names stay on the disk.** The list goes to other people, and the names of partitions and serial numbers belong to the owner. It shows the model of the disk, sizes and kinds.

**One driver cell serves all NVMe controllers of the PC.** If one fails, only its disks disappear, and the list says why. If the driver itself crashes, the manager starts it again like any other cell.

**The driver tells the disks before the power goes.** Otherwise they count an unexpected loss of power, and that number stays forever. So the manager asks cells that need it to finish, waits for them up to a limit, and only then switches off or restarts.

**Settings are never kept on a disk that is only read,** even if it is an exact copy of the stick.

**It is written for the class of devices,** not for single models, because the specification covers them all.

## Alternatives

- **Write from the start and lock it with a setting.** One mistake in the check would be enough to lose data.
- **A cell for each controller** would separate them better. Few PCs have more than one, and the manager starts one cell for each driver.
- **SATA first.** More old PCs have it. We build what we can test, and the first PC with a list of its hardware has NVMe.

## Consequences

- The installation needs new code in the driver, and with it a new decision.
- The storage cell can now read every disk. It still writes only to the file with the right id on the stick, see [ADR 0015](0015-save-on-the-stick.md).
- Disks with blocks larger than 4096 bytes or with extra bytes for each block are not read. The list only says that there are some.
- If the firmware is set to RAID, it can hide an NVMe disk behind another device. Then the list does not show it as a disk.
