# ADR 0015: Save in files that only get overwritten

- **Status:** Accepted
- **Date:** 2026-12-23

## Context

EvolOS should remember the chosen models, the keyboard layout and the address after a restart. It starts from a USB stick that also holds files of the user, and that can be pulled out at any moment. Writing a file system is one of the easiest ways to destroy the data of others.

## Decision

**The firmware creates the files, EvolOS only overwrites them.** At the start, the boot part creates the folder `EVOLOS/SAVED` through the firmware if it is missing. Later, the cell `storage` looks up where the content of a file is and writes only there. It never changes the list of files or the table of used space, so it cannot damage another file.

**Every settings file has a random id.** The boot part reads it and passes it on. The storage cell writes only to a file with this id, so it never touches a second stick or a disk of the PC by mistake.

**Two halves take turns.** The new settings go into the half with the older ones, with a counter and a checksum. If the power fails in the middle, the last saved settings are still complete in the other half. After writing, the cell reads everything back and only then counts it as saved.

**Settings are lines of text** with a name and a value. The storage cell does not know what they mean. The chat reads them like the words of a stranger: a line it does not understand is ignored, and a model has to be in the home network.

**The list of the hardware is a text file,** `HARDWARE.TXT`, because people open it on another PC and send it to us. It needs no two halves. At every start, the boot part writes the model of the PC and a notice that the devices are missing. The storage cell then writes the whole list and replaces the notice last. So the file never shows another PC, and a list that is not finished says so. It names devices, but no serial numbers.

**What the user does now counts more** than what was saved. Changes are collected for a moment and written together, which is gentle to the stick. The chat speaks of saving only when it does not work.

**The USB driver lends disks as numbered blocks.** Any later disk driver can offer the same service, and the storage cell stays as it is.

## Alternatives

- **A complete driver for FAT32** could create and extend files, but a mistake would hit the user's own files. It can come when users save documents.
- **A partition of its own** would be cleaner, but a stick that is only copied has none. After an [installation](0047-install-on-a-disk.md), EvolOS has one.
- **Variables of the firmware** need no driver. They wear out a chip on the mainboard and can stop some PCs from starting.

## Consequences

- The settings stay readable on the stick, also on another PC. Passwords and keys must not go there before there is a safe place for them.
- A saved server is used after a restart without asking again, because the user agreed to it before.
- Only sticks with FAT32 and blocks of 512 bytes can be written. If the firmware cannot write to the stick, EvolOS runs on and forgets the settings when it is switched off.
- The storage cell can write to every USB disk, and to the disk from which EvolOS started. The kernel cannot limit it to one file, so its code is small and the rules about the id and the files are tested.
- Conversations are not saved. They need the data service of the [plan](../plan.md#46-data-storage-and-device-cache) with encryption.
