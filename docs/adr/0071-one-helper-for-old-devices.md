# ADR 0071: One helper measures and listens on old devices

- **Status:** The helper and its place in the documentation were decided by the maintainer on 2026-12-29. How it works is proposed. The first two steps are built
- **Date:** 2026-12-29
- **Builds on:** [ADR 0029](0029-evolos-embedded.md), [ADR 0068](0068-upcycling.md)

## Context

An [analysis](0068-upcycling.md) soon needs more than photos: Which contact is the ground? Which one carries 3.3 V? Does one of them say something while the device starts? People use a meter, an adapter for serial ports and one more adapter for each kind of chip for this. Most have none of them. An ESP32 costs a few euros, and EvolOS Embedded already runs on it.

> "ja generalhelfer bauen und nimm ihn in die Doku auf, das wird unser universal analysetool."

In English: yes, build the general helper and put it into the documentation, it becomes our universal tool for analyzing.

## Decision

**An ESP32 with EvolOS Embedded is the helper.** It is no firmware of its own: every device with EvolOS Embedded 0.9.0 or newer can do it on a free pin, without a description. How to connect it: [embedded/README.md](../../embedded/README.md#the-helper-for-old-devices).

It comes in steps, and each one can do more harm than the one before:

| Step | What it does | State |
|---|---|---|
| 1 | Measures a voltage and listens to a serial port | Built. It runs on an ESP32-C3, but nobody has connected it to another device yet |
| 2 | EvolOS makes the helper and uses it in an analysis: the AI says which contact to touch, and gets the result itself | Built, and tried in QEMU with a board that is a program. Not tried on a real PC yet |
| 3 | Reads memory chips, for a way back before anything changes | Open |
| 4 | Talks to a chip and loads a program into it | Open |

Rules for step 1:

- **It never sends.** The pin is an input. No message makes the helper drive a contact of an unknown board.
- **Measure first, then listen.** The wire for measuring has two resistors and takes up to 13 V. The wire for listening takes up to 3.3 V only.
- **It finds the speed of a serial port by itself,** from the length of the pulses. A person does not have to know what a baud rate is.
- **A pin with a task is refused,** because it could disturb what is connected to it.
- **It needs the right to develop,** like a new description. What a device says while it starts can contain passwords.
- **A chip that cannot measure says so.** So far, only the ESP32-C3 measures. Both chips can listen.

### In an analysis

> "Ich will das ja nicht mir Dir hier machen, sondern EvolOS soll das machen."

In English: I do not want to do this with you here, EvolOS is to do it. The maintainer said this on 2026-12-29 to the AI that builds EvolOS. If somebody has no helper yet, EvolOS offers to make one after the first look at the old device, and both go on from there.

- **The AI chooses, the person touches, EvolOS reads.** A step names one contact and shows how to connect the wire. The value is on the screen while the person holds the wire. A button gives it to the AI.
- **Numbers of the helper count as measured.** The AI must not guess a value or ask the person to type one in while a helper is there.
- **Only a helper at USB is used,** not one in the network. So a person sees which board it is.
- **What a device said while it started goes to the AI only after the person has seen it,** because it can contain passwords.

### Making the helper

- **The person plugs in an ESP32-C3 and agrees once.** The page says what is on the board and that it will be replaced. Until then, EvolOS only looks.
- **The firmware comes with EvolOS.** It is a file of the running version, so it gets newer with each update, and the cell `devices` can read no other file. EvolOS checks its signature and sum first.
- **There is no way back to the old content.** A saved copy could contain passwords, and [the stick has no safe place for it](0032-devices-over-usb.md#decision). A person who wants to keep it saves it [with the tool on a PC](../../embedded/README.md#save-and-replace-what-is-on-a-board) first.
- **The part that lets the board start is written last.** If the cable is pulled out before, the board takes the next try. It cannot break for good, because the program that receives the firmware is in the chip itself.
- **A board with an older EvolOS Embedded keeps its settings.** It gets only the firmware.
- **Only the ESP32-C3 with 4 MB,** because only it measures. Locked and encrypted chips are left alone.

## Alternatives

- **Installing from a website.** It works in some browsers, but then a person needs a second PC in the middle of an analysis.

- **An adapter that can be bought for each task.** They work, but each one is another thing to buy, and the AI cannot read most of them.
- **A firmware only for the helper.** Then updates, pairing and encryption would exist twice.
- **The adapter of a manufacturer,** such as the CC Debugger of Texas Instruments. It only fits some chips of that manufacturer.

## Consequences

- The helper has only a few free pins, so it looks at one contact at a time and not at a whole field.
- It is slower than a real logic analyzer and does not replace one.
- What is heard before the speed is known is lost. Start the device once more to see the beginning.

## Open

- How EvolOS shows the helper in an analysis
- Contacts with 1.8 V, which a wire for 3.3 V may not hear
- Measuring with the ESP32, and installing on it from EvolOS
- A helper in the network, so that the old device can be somewhere else
