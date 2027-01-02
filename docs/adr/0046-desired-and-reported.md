# ADR 0046: Desired and reported state, and rules on the device

- **Status:** Accepted by the maintainer on 2027-01-02
- **Date:** 2026-12-27

## Context

A command and what really happened are two different things. If they are mixed up, an automation builds on something that is not true.

The maintainer decided on 2026-12-27 that automations in EvolOS always work with two states: what is desired, and what is reported. This record says how, and begins with [EvolOS Embedded](0029-evolos-embedded.md). [Issue 38](https://github.com/Rothy/EvolOS/issues/38) follows the rest of EvolOS.

## Decision

**Every output has a desired and a reported state.** The desired one says who wants it: nobody yet, somebody who switched it, or its rule. The reported one is measured at the pin, and only the device can say it. If the device does not do what is desired, it says why.

**Rules are data, and the device runs them.** There are three kinds: again and again, for a time after an input goes on, and between two limits of a measured value. They need neither EvolOS nor a network nor a new firmware. Since firmware 0.10.1, the time after an input begins anew when the input goes on again, as in [EvolOS](0052-automation.md). Before, it could not be made longer. Whoever needs a fixed end sets the longest time.

**An output has at most one rule.** So rules cannot contradict each other, and nobody has to find out whether they do.

**The order is fixed.** The longest time of an output always wins, then whoever switched it, then the rule. What an input started before somebody switched the output is over. Nothing sent from outside can make the longest time longer, except changing the rule, which needs the right to develop.

**Without a value, the output is safe.** A sensor that is gone or measures nothing new for ten seconds has no value.

**After a start, only the rules are left.** What somebody switched is not kept, so an old wish never comes back after a power failure.

**A command needs no number and no time at which it ends, for now.** It comes over a connection that keeps the order and refuses anything recorded, and the device answers at once. Both are needed as soon as commands wait somewhere, for example when [devices talk to each other](https://github.com/Rothy/EvolOS/issues/39).

## Alternatives

- **A small program on the device.** It could do more, but nobody could check easily what it does. It stays possible as an [ability](https://github.com/Rothy/EvolOS/issues/13).
- **Rules only in EvolOS.** Easier, but a light would stop blinking and a pump would not stop when EvolOS is off.
- **Several rules for an output, with priorities.** They are hard to understand for the person who has to find out why a light is on.

## Consequences

- The firmware 0.5.0 is needed. An older one answers that it does not understand.
- The device looks at its rules every ten milliseconds. While it draws a new picture on its screen, it is late by about a tenth of a second. A shorter press can be missed then, and pulses for a coil need another solution.
- The longest time begins again after a restart. A device that restarts all the time could keep an output on for longer.
- If the memory with the rules is damaged, no rule runs, and their longest times are gone too. The outputs start in their safe state.
- "Reported" is about the pin. That a pump really pumps can only be known from a sensor.

## Open

- A rest between two times, so that a relay or a motor can cool down
- Conditions with the time of day. The device does not know it.
- Making a rule in EvolOS, from the chat and in the view of a device
