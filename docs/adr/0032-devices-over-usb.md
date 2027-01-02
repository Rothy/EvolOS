# ADR 0032: EvolOS looks at what is plugged in over USB

- **Status:** Accepted by the maintainer on 2027-01-02. [ADR 0053](0053-get-to-know-a-device.md) extends it to devices that are no microcontrollers
- **Date:** 2026-12-26

## Context

Somebody plugs a microcontroller into EvolOS and wants to use it. Today, a person has to know the board, choose it from a long list and look for a tool. The goal is that EvolOS says what it is and offers the right system: [issue 17](https://github.com/Rothy/evolOS/issues/17).

Most boards say little over USB. Some chips have USB inside and name their maker. Most boards have an extra USB chip that makes a serial port, and the same chip is in printers, machines and measuring devices. To find out more, somebody has to send something, or start the board again.

## Decision

**Three parts, each with one task.**

| Part | Knows | Does not know |
|---|---|---|
| [Driver for USB](../../drivers/usb/xhci) | How each USB chip wants its requests | What is behind it |
| [`embedded/recognize`](../../embedded/recognize) | How chips answer, what a firmware says about itself | Ports. It takes bytes and the time, and returns bytes |
| [`devices`](../../services/devices) | Which ports are there, and what may happen with them | USB and chips |

The [tool for the PC](../../embedded/cable) uses the same recognition, so it can be tried on real boards without EvolOS.

**Nothing opens a port with an unknown machine by itself.** Its two extra wires can restart what is behind it, in the worst case a machine that is running. EvolOS looks by itself only if the USB numbers belong to the USB inside a chip of Espressif. Otherwise, a person decides.

**A look only reads.** It first asks whether EvolOS Embedded runs there, which restarts nothing. If not, it starts the chip in the program from the factory, reads chip, memory and firmware, and starts it normally again.

**The old firmware is read before anything is replaced.** The tool on a PC writes it to a file. EvolOS keeps it only in memory until it is switched off, because it can contain passwords and the stick has no safe place for them. A lasting backup is to become a part of the device management. [`embedded/recognize`](../../embedded/recognize) takes orders for pieces of 64 KB. The chip adds up each piece in its own memory, so a saved or written one counts only if both sides have the same. Nothing is loaded into the chip for it: the program from the factory is slower than the one that the tools of the manufacturer load, but there is nothing more to trust or to deliver. A chip that is locked or encrypted gets no orders.

**One owner.** Only the cell `devices` gets serial ports. A port has a number that is never used again, so a late message cannot reach another device. If the cell or the driver starts again, all ports are closed and reported again.

**Nothing gets lost and nothing piles up.** The driver reports each finished write. If the reader is slow, it stops receiving.

**The page of the devices shows it.** What is plugged in stands above the list, with one button for what makes sense next: **Find out** for an unknown port, **Pair** for a device with EvolOS Embedded. [Pairing](0030-pairing.md#how-evolos-does-it) uses the same port, so a look and pairing never happen on it at the same time.

## Alternatives

- **A list of boards by their USB numbers.** Boards with the same USB chip look the same, so it would often be wrong.
- **Looking at every port without a question.** More comfortable, and right for most boards. But one restarted machine is worse than a hundred questions.
- **A cell for each serial driver.** All of them need the USB controller, which only one driver can have.
- **Recognition inside the driver.** It would read text from unknown devices in the part that can reach memory by itself.

## Measured

On 2026-12-26, with the tool on a PC, for all 4 MB:

| | ESP32-C3, USB inside | ESP32 behind a CP210x |
|---|---|---|
| Save | 50 s | 48 s |
| Install EvolOS Embedded over the same version, without its settings | 30 s | 16 s |

Both boards got their old memory back and ran as before.

## Consequences

- A chip from another maker is found as a port, but not named.
- A board tells its chip and not what is soldered to it. Parts are found [once EvolOS Embedded runs](0031-parts-on-a-bus.md).
- A saved memory can contain passwords of the user. EvolOS never writes it to the stick.
- What a device says about itself proves nothing. Names from it are shown, never obeyed.

## Open

- Saving and going back from EvolOS. The tool on a PC can do it. EvolOS can [install on an ESP32-C3](0071-one-helper-for-old-devices.md#making-the-helper), without a way back.
- Chips from other makers, such as the RP2040.
