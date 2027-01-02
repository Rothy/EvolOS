# ADR 0050: Devices talk directly to each other

- **Status:** Accepted by the maintainer on 2027-01-02. The points marked with a date were decided before.
- **Date:** 2026-12-27

## Context

A button on one device should switch a lamp on another one, also while EvolOS is off. Until now a device only answered, so everything between two devices had to go through EvolOS. See [issue 39](https://github.com/Rothy/EvolOS/issues/39). It is step 4 of [the home](0048-home-automation.md).

## Decision

**EvolOS introduces the devices, over the network, if a person agrees** (2026-12-27). Without this, somebody would have to connect each device with a cable again. It is no new power for EvolOS: whoever has the right to develop can already install another firmware.

- The device that acts gets a **permit**: the key of the other one, and one function. The other device may read and switch this function and nothing else.
- The device that wants something gets a **target**: a name, the key and the addresses of the other device, and the function there. Its [rules](0046-desired-and-reported.md) use a target like an output of their own.

**They use the same messages and the same encryption** as [EvolOS and a device](0030-pairing.md). An address only says where to look, and IPv6 comes first. The key decides.

**The desired state goes to the device, the reported one comes back.** Both keep the last twelve changes with the time, who wanted it, and what the pin did. They are there for an EvolOS that was off. So far, only the [tool on a PC](../../embedded/README.md#devices-that-use-each-other) reads them.

**Only the newest wish is sent.** If the other device does not answer, the old wishes are forgotten and not sent late. The pauses between two tries grow from a quarter of a second to five seconds.

**The last wish counts, from a device or a person.** A light switch on the wall has to work also after somebody used EvolOS.

**If the device that asked fails, the other one keeps its state** (2026-12-27). Otherwise a light would go out because its switch has no power. The longest time of the output limits it, if it has one.

**A device that starts again gets the wish again.** The other one looks once a minute whether this happened. It does not touch what somebody else wanted meanwhile.

**Nobody passes anything on.** A device cannot give away what a third one allowed it.

## How EvolOS introduces them

Built on 2026-12-28, in [`services/devices`](../../services/devices/src/introducing.rs) and on the [page of a device](../../views/devices/src/together.rs).

1. A person selects **Use something of another device** on the page of the device that wants something. They choose the other device, one of its outputs, and a name for it here.
2. One consent says what it means: the first device can then switch this output by itself, without asking anybody and also while EvolOS is off. A rule on the other device for this output then stops until that device starts again. It warns if the output can do harm, or if nobody has said yet whether it can.
3. EvolOS looks at what the first device uses already. Then the other device gets the permit, and after that the first one gets the target. If the target fails, EvolOS takes the permit back.
4. If the other device moves to a new address at home, EvolOS tells the first one. An address in the internet is never handed on. If a device says again and again that it has moved, the pause grows from a minute to an hour, because each new address wears out the memory of the first one.

- **What it needs on both devices:** the right "develop", a connection, and firmware 0.6.4. A person must have accepted the functions of both. Only the active manager of a [unit](0051-units.md) does it, also if a person asks for it at another one, and one introduction after the other.
- **An introduction alone switches nothing.** The first device needs a rule that uses the name. EvolOS writes only rules for one device alone, so the [tool on a PC](../../embedded/README.md#devices-that-use-each-other) does it. The page says so.
- **The devices are the truth.** EvolOS compares each time it connects to a device, and after its functions changed. If one of the two does not have its part any more, the page says so and offers **Set up again**.
- **At the end,** the first device forgets the target and its rule for it, and the other one forgets the permit. The output keeps its state: what is on stays on. The page says so before.
- **An end needs no right in EvolOS and is never forgotten.** It is saved. A device hears of it also while it loads new firmware. If it cannot be reached, it hears of it later, also after a restart of EvolOS or from the next active manager. Until the other device has heard it, the first one can still switch the output.
- **If a device is removed from EvolOS,** its introductions end too. EvolOS tells the device that is still in the list. The removed one hears nothing.
- **If EvolOS restarts in the middle of an introduction,** it ends it on both devices, because nobody waits for it any more.

**Tested on a PC, and tried with boards.** The tests of `services/devices` run the code of the firmware on boards that exist only in memory. They lose answers and connections in each step, restart EvolOS in each state and change the active manager. The page was tested with messages that we wrote. In QEMU, a person introduces two fake devices that run the code of the firmware, one uses the light of the other, and the end arrives also at a device that was away. There, the test passes the bytes between the two devices on by itself. On 2026-12-28, EvolOS in QEMU introduced two ESP32-C3 to each other, and an ESP32-C3 to an ESP32, all with firmware 0.8.0. An introduction took about 0.4 seconds. A rule on the first board then switched the output of the other one, also after EvolOS had ended. The end arrived at once, or 10 to 15 seconds after a board was back. An agent watched this with the tool for the cable. On 2026-12-29, a person pressed a real button on one ESP32-C3, and the light of the other one went on. Not tried: an ESP32 as the one that asks, an end while the one that asks is away, and EvolOS on a real PC.

## Alternatives

- **Everything through EvolOS.** Easier, but the light switch would depend on a PC.
- **A broker in the home network, as with MQTT.** One more computer that always has to run, and that sees everything.
- **Messages to all devices at once.** Fast for many lamps, but they need a key that all of them share. It can be added later.

## Consequences

- A connection for each wish takes about a third of a second for its keys on an ESP32-C3. That is fine for a light, and too slow for a dimmer.
- **Measured on 2026-12-27** with two ESP32-C3 Super Mini in a home network with a weak signal (-75 to -81 dBm), one wish every three seconds for a minute: 19 changes arrived, most after 0.7 seconds, four after 1.8. Once, the other device was not reached for about ten seconds, and the changes in between were skipped. Then it went on by itself.
- Calls go out one after the other. If a device cannot be reached, others wait for up to three seconds.
- A device has room for four permits and three targets. They share one place in its memory.
- A device has four places for connections, for every EvolOS and all devices together. Each running EvolOS keeps one all the time. With two places, as before 0.6.3, two of them kept every other device out. Now, if all four are taken for a while, a quiet connection ends. One that asks more often than every 1.5 seconds stays, so four of those would still keep others out.
- The events are gone after a restart, and blinking leaves none.
- With the tool for the cable, the firmware 0.6.0 is enough on both devices. EvolOS asks for 0.6.4: 0.6.3 does not start on an ESP32, and older ones have only two places for connections.
- **EvolOS does not know every permit.** Somebody can have given one with the tool. Or an active manager gave it and was replaced before the others had its copy. EvolOS neither shows nor ends such a permit, and it takes one of the four places. `permits` of the tool shows all of them, and `forbid` ends one.
- **A list with introductions can be read only by this version of EvolOS and newer ones.** The file with the devices has a new form as long as there is an introduction, also one that still has to end. An older EvolOS leaves the file as it is and shows no devices. As a passive manager, it gets no new copy. So all managers of a unit need this version. After the last introduction has ended, an older EvolOS can read the list again.

## Open

- Keeping the connection open between two wishes. It would save the time for the keys, but it takes one of the four places on the other device.
- When a wish ends. [ADR 0048](0048-home-automation.md) says that a wish from elsewhere has a sender and an end. The sender is there, but a wish stops the rule of the output until a person lets the rule go on.
- Reading in EvolOS what a device did while EvolOS was off.
- Writing the rule in EvolOS, together with the introduction.
- Whether the first device really reaches the other one. EvolOS knows only that both have their part. The first device knows more once a rule runs, but EvolOS does not ask for it yet.
- Finding a device again if its IPv4 address changed and the router blocks IPv6. EvolOS sends the new address only if the first device knows no IPv6 address of the other one.
