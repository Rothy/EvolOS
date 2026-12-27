# ADR 0050: Devices talk directly to each other

- **Status:** Proposed. The points marked with a date were decided by the maintainer.
- **Date:** 2026-12-27

## Context

A button on one device should switch a lamp on another one, also while EvolOS is off. Until now a device only answered, so everything between two devices had to go through EvolOS. See [issue 39](https://github.com/Rothy/EvolOS/issues/39). It is step 4 of [the home](0048-home-automation.md).

## Decision

**EvolOS introduces the devices, over the network, if a person agrees** (2026-12-27). Without this, somebody would have to connect each device with a cable again. It is no new power for EvolOS: whoever has the right to develop can already install another firmware.

- The device that acts gets a **permit**: the key of the other one, and one function. The other device may read and switch this function and nothing else.
- The device that wants something gets a **target**: a name, the key and the addresses of the other device, and the function there. Its [rules](0046-desired-and-reported.md) use a target like an output of their own.

**They use the same messages and the same encryption** as [EvolOS and a device](0030-pairing.md). An address only says where to look, and IPv6 comes first. The key decides.

**The desired state goes to the device, the reported one comes back.** Both keep the last twelve changes with the time, who wanted it, and what the pin did. EvolOS gets them later if it was off.

**Only the newest wish is sent.** If the other device does not answer, the old wishes are forgotten and not sent late. The pauses between two tries grow from a quarter of a second to five seconds.

**The last wish counts, from a device or a person.** A light switch on the wall has to work also after somebody used EvolOS.

**If the device that asked fails, the other one keeps its state** (2026-12-27). Otherwise a light would go out because its switch has no power. The longest time of the output limits it, if it has one.

**A device that starts again gets the wish again.** The other one looks once a minute whether this happened. It does not touch what somebody else wanted meanwhile.

**Nobody passes anything on.** A device cannot give away what a third one allowed it.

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
- The firmware 0.6.0 is needed on both devices.

## Open

- Keeping the connection open between two wishes. It would save the time for the keys, but it takes one of the four places on the other device.
- When a wish ends. [ADR 0048](0048-home-automation.md) says that a wish from elsewhere has a sender and an end. The sender is there, but a wish stops the rule of the output until a person lets the rule go on.
- Introducing devices in EvolOS itself. So far only the [tool for the cable](../../embedded/README.md#devices-that-use-each-other) does it.
- Finding a device again if its IPv4 address changed and the router blocks IPv6
