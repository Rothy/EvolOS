# ADR 0031: A device finds the parts on its bus by itself

- **Status:** Accepted by the maintainer on 2027-01-02
- **Date:** 2026-12-26

## Context

Many sensors and small screens share two wires, a bus called I2C. Until now, a [description](0029-evolos-embedded.md) could only say what is on a single pin. A person would have to look up each part, its address and its registers.

The goal is that somebody connects a microcontroller to EvolOS, and it says itself what is on it. This is the first step.

## Decision

**The description names only the two pins of the bus.** Nobody writes down which parts are on it. A device has at most one bus.

**The device searches for known parts only, and only by reading.** It looks again every ten seconds, so a part can be added or replaced while the device runs. A part is certain if it says a number of its own. If it has none, the device says "probably".

**A driver knows neither the chip nor the board.** Drivers are in [`embedded/parts/`](../../embedded/parts), one folder for each part. They use the interface `embedded-hal`, for which many drivers exist already. We take a good one instead of writing our own, for example for the screen.

**All drivers are inside the firmware.** A device cannot load code, so a new driver comes with a [signed update](0028-updates-for-devices.md) that goes back if it fails.

**A value carries its own name and unit.** So EvolOS can show a part that it has never heard of. Values are whole numbers in thousandths of the unit.

**A screen shows something useful at once:** the name of the device and the first two values. Nobody has to set it up.

**EvolOS can ask what the screen shows.** The device draws the same picture once more, in pieces, and sends its dots. So EvolOS shows the real picture without knowing fonts or parts, and the device needs no memory for it.

## Alternatives

- **Asking every address.** It would find unknown parts too, but only their number, and reading can already disturb some parts.
- **Naming the parts in the description.** It would be certain also for parts without a number. But it is the work that we want to take away. It can be added if two parts ever look the same.
- **One type of message for each kind of sensor.** Each new kind would need a new EvolOS and new messages.

## Consequences

- The part at the address of the screen gets commands for a screen, although it has no number of its own. Another part there could be confused by them.
- While the device sends a new picture, it does nothing else for about a tenth of a second.
- An older firmware does not know a bus. If an update goes back to one, it uses no pin until it gets another description.

## Open

- How a part from the [catalog](https://github.com/Rothy/evolOS/issues/13) becomes a firmware: who builds it, and who signs it.
- What a person can show on the screen, made in EvolOS: [issue 18](https://github.com/Rothy/evolOS/issues/18).
- Whether the device should also offer pins for a bus by itself, for boards that nobody has described: [issue 17](https://github.com/Rothy/evolOS/issues/17).
