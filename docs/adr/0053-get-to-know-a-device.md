# ADR 0053: EvolOS gets to know a device in stages

- **Status:** Proposed. The points marked with a date were decided by the maintainer.
- **Date:** 2026-12-27

## Context

EvolOS should recognize many more devices, above all old ones, and give them a second life. The maintainer asked on 2026-12-27 whether a USB port can be searched even if no device announces itself, and wants to go in stages: first only observe, then more where possible, up to EvolOS or [EvolOS Embedded](0029-evolos-embedded.md) on the device.

[ADR 0032](0032-devices-over-usb.md) decided how EvolOS looks at a microcontroller. [Issue 41](https://github.com/Rothy/EvolOS/issues/41) describes the way for appliances.

## What is possible at a silent port

**A USB device that does not announce itself cannot be asked.** It tells the PC that it is there by pulling a data line up. Without that, there is no address to which a question could go, and a charge-only cable, a dead chip and an empty port look the same ([xHCI](https://cdrdv2-public.intel.com/625472/625472_xHCI_Rev1_2b.pdf), 4.19 and 5.4.8).

Much is possible one step later:

| Case | What EvolOS can do |
|---|---|
| Too much current at the port | The controller reports it. EvolOS does not read this yet |
| Something announces itself, but does not answer properly | Say at which step it failed, and what helps: another cable, another port, holding the button BOOT |
| It answers, but nothing fits it | Read all that it says about itself, and look up its name |
| A serial port with something unknown behind it | Listen. This is where most of the old devices are |

## Decision

### Six stages

| | Meaning | Who agrees |
|---|---|---|
| **Noticed** | The port reports something, but nobody answers | Nobody |
| **Recognized** | EvolOS read what every USB device has to tell, and looked up the name | Nobody |
| **Observed** | EvolOS listens and sends nothing | A person, once for each device |
| **Asked** | EvolOS speaks one known protocol and only reads | A person, who says what kind of device it is |
| **Used** | A driver runs, or EvolOS switches something | A person. What can do harm asks each time |
| **Taken over** | EvolOS or EvolOS Embedded replaces what was on it | A person, each time, after the old content was saved and checked |

- **No stage includes the next one.** The AI may propose a step, and only a person agrees.
- Each device keeps its stage. The list shows it, with one button for the next step that makes sense.
- **Most devices will never reach the last stage,** and EvolOS says so. Observing an old meter can be more useful than replacing its firmware.
- A locked device stays as it is. EvolOS breaks no protection.

### Rules for asking

These come from how real devices behave, not from caution in general:

- **Even opening a serial port can restart what is behind it,** because many boards connect its extra lines to their reset. So "observed" already needs a person. EvolOS does it by itself only with chips whose USB numbers prove that nothing can happen.
- **No trying of protocols one after another.** A machine can misread a question. A person says "3D printer", "meter", "board" or "I don't know", and then exactly one protocol is tried. With "I don't know", EvolOS only listens.
- **Never 1200 baud on a port that is part of the device.** With some boards this is the order to start the [program for replacing the firmware](https://github.com/arduino/ArduinoCore-avr/blob/master/cores/arduino/CDC.cpp).
- **Never unknown orders of a manufacturer.** They can overwrite settings and firmware.
- **Orders that delete are not in the code** as long as no stage needs them, for example the one with which an STM32 removes its protection and [erases its memory](https://www.st.com/resource/en/application_note/an3155-how-to-use-usart-protocol-in-bootloader-on-stm32-mcus-stmicroelectronics.pdf).
- Names from a list are a hint. Thousands of products share the numbers of the same USB chip.

### A small device as the second pair of eyes

A PC sees only USB. A device with EvolOS Embedded sees more: sensors that send over Bluetooth, the remote control of an old air conditioner, or a serial line inside an appliance, on which it only listens. This is often the best way to old devices without USB.

It never searches for unknown contacts by driving them, because two outputs could work against each other. It is never connected to mains voltage. Whoever opens an appliance that has it needs to know what they do.

## Steps

| | What | Benefit | Effort | Test |
|---|---|---|---|---|
| 1 | Say why a port failed, and what helps | High | Small | Host, a bad cable |
| 2 | Names from the public list [usb.ids](http://www.linux-usb.org/usb.ids), and everything a device says about itself | High | Small to medium | QEMU |
| 3 | The stage of each device, kept and shown | High | Medium | QEMU |
| 4 | Listen on a serial port and say what it could be | High | Medium | QEMU with prepared texts |
| 5 | Ask in one protocol: 3D printers, modems, Modbus | Medium | Small each | QEMU with prepared answers |
| 6 | Recognize boards that wait for a new program: RP2040, STM32. And phones with Android | Medium | Small | Real boards |
| 7 | Sensors over Bluetooth, through EvolOS Embedded | High | Medium to large | Real devices |
| 8 | Infrared, through EvolOS Embedded | Medium | Medium | Real devices |
| 9 | EvolOS Embedded on another chip, first the RP2040 | Medium | Large | Real boards |

Old PCs need none of this. They start from the stick already, and are the most useful second life of all.

## Alternatives

- **Search all ports without a question.** More comfortable, but it restarts machines, and at an empty port it finds nothing.
- **Read the USB-C controller.** It is the only part of a PC that can notice a silent device. But only some PCs offer it, and it is much work for one hint.
- **Phones, routers, webcams and scanners first.** Each needs a lot of work for one family. Phones and routers are mostly locked as well.
- **Search for service contacts inside a device with JTAG.** Too risky for the device, and too hard for the person.

## Consequences

- EvolOS knows the serial chip PL2303 by name, but has no driver for it. What is behind it stays out of reach until then.
- EvolOS must say clearly that it found nothing because it cannot see it, not because nothing is there.
- Whether a person may replace the firmware of a device they own depends on the country. EvolOS does not decide that.

## Open

- Which appliance is the first one, see [issue 41](https://github.com/Rothy/EvolOS/issues/41)
- Whether each USB chip can open its port without a pulse on the extra lines. This has to be measured.
