# ADR 0047: Install EvolOS on a disk

- **Status:** Accepted
- **Date:** 2026-12-27

## Context

EvolOS starts from a USB stick and only reads the disks inside the PC, because the driver for NVMe has no command to write ([ADR 0016](0016-read-disks-before-writing.md)). People who want to keep EvolOS need it on a disk. That erases a disk, and nothing can bring its content back. So the most important question is who can write where, and when.

## Decision

**A person chooses the disk and confirms at the PC.** Setup shows every disk with its model, its size and what is on it. The question names the disk and what is lost, and the Enter key alone says no. The model cannot ask for an installation, it can only open this page.

**The whole disk is erased.** EvolOS does not install itself beside another system and does not change partitions of others. The disk that EvolOS runs from cannot be chosen.

**A small cell of its own installs.** The cell `install` starts only after the confirmation and ends when it is done. It gets two things: the one disk, and what EvolOS started from, for reading. It is a fixed program without a model.

**The driver opens one disk at a time to one cell.** Without the manager, it still refuses every wish to write before anything reaches a disk. The manager names one disk with its size and its model, together with a channel. Only through this channel can this disk be written, and only this one. For everybody else, the disk is gone until the channel closes. If name or size do not fit, nothing is opened. The driver knows two new commands, Write and Flush. A test compares all commands with a fixed list.

**The start disk is the only other one that opens.** After an installation, settings, views, drivers and models have to be saved on the disk. If the boot part was loaded from an NVMe disk, it passes on the random number of that partition. `storage` finds the disk with this partition, and the manager opens it. If two disks carry the same number, none is opened. The manager then opens only this one disk again. If EvolOS started from a stick, `storage` can write to no disk inside the PC at all.

**The copy is a FAT32 partition in a GPT.** Every firmware with UEFI can start from it, and the storage cell can already save there. The installer copies the folders `EFI` and `EVOLOS` as they are, with all folders in them. It knows no list of files. So the locked file with the keys comes along, which the question says. If a stick has another one later, Setup offers to copy it. `storage` first writes the new file completely, and only then the old one gives way, so a power cut leaves one of the two. The saved files get a new random id, because otherwise the disk and the stick could be mistaken for each other.

**What makes the disk start is written last.** First the installer erases the old partition table, then it writes the files, reads all of them back and compares them. Only then come the two copies of the partition table, and at the very end the first block of the disk, without which the firmware sees no partitions. After a power cut, the disk either starts completely or not at all, and the installation can be repeated from the stick.

**There is room for a second version.** The partition gets up to 64 GB, and the installer refuses a disk on which the files do not fit twice, apart from the models. An update can place the new version beside the old one and keep the old one until the new one has started. How it does that is a decision of its own.

## Alternatives

- **Let `storage` write to the disk.** It would need no new cell, but then the cell that reads all disks could also erase all of them.
- **Copy the stick block by block.** It is simple, but it also copies free space and the private files beside EvolOS, and the partition would keep the size of the stick.
- **Several partitions,** for the start, the system and the data. The boot part and `storage` only know FAT32, so today they would be the same file system three times. The rest of the disk stays free for a better one.
- **Ask to type the name of the disk.** It protects better against a quick yes, but it is hard to do in every language and with a mouse only. Naming what is lost and a safe Enter key are enough together with a disk that the person had to select first.

## Consequences

- The driver can write now. A mistake in it could destroy data, so tests check that nothing changes on any other disk.
- Without an IOMMU, a driver that was taken over can still reach all memory and with it every disk. That was true before.
- Only NVMe disks with blocks of 512 bytes can be used. For others, Setup says why. SATA disks have no driver yet.
- The firmware decides from which disk a PC starts. On some PCs, a person has to choose the disk in the boot menu.
