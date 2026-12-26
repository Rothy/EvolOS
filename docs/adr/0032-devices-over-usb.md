# ADR 0032: EvolOS looks at what is plugged in over USB

- **Status:** Proposed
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

**One owner.** Only the cell `devices` gets serial ports. A port has a number that is never used again, so a late message cannot reach another device. If the cell or the driver starts again, all ports are closed and reported again.

**Nothing gets lost and nothing piles up.** The driver reports each finished write. If the reader is slow, it stops receiving.

## Alternatives

- **A list of boards by their USB numbers.** Boards with the same USB chip look the same, so it would often be wrong.
- **Looking at every port without a question.** More comfortable, and right for most boards. But one restarted machine is worse than a hundred questions.
- **A cell for each serial driver.** All of them need the USB controller, which only one driver can have.
- **Recognition inside the driver.** It would read text from unknown devices in the part that can reach memory by itself.

## Consequences

- A chip from another maker is found as a port, but not named.
- A board tells its chip and not what is soldered to it. Parts are found [once EvolOS Embedded runs](0031-parts-on-a-bus.md).
- What a device says about itself proves nothing. Names from it are shown, never obeyed.

## Open

- The page that shows what was found and asks the person.
- Saving the old firmware, installing EvolOS Embedded and going back, from EvolOS.
- Chips from other makers, such as the RP2040.
