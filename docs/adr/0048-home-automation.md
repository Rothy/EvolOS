# ADR 0048: EvolOS is the center of the home and connects Home Assistant

- **Status:** Proposed. The direction is decided, the parts under "Proposal" are not.
- **Date:** 2026-12-27

## Context

[ADR 0029](0029-evolos-embedded.md) left home automation for later. Since then, devices [run rules](0046-desired-and-reported.md) by themselves, and EvolOS manages them. So the question is what EvolOS does next to [Home Assistant](https://www.home-assistant.io/), which many homes use already.

If both sides have rules, nobody sees in one place why a light is on. Copying rules from one side to the other does not help: both can change them, and they drift apart.

## Decision

The maintainer decided on 2026-12-27:

- **EvolOS connects Home Assistant, not the other way round.** EvolOS is the center. Home Assistant brings in the devices that EvolOS cannot reach itself. In the long run, a home should be able to do without it.
- **The lowest level always works.** Devices talk directly to each other where a rule needs it, normally over IPv6 in the network that is there. A light switch must not depend on EvolOS, Home Assistant or the internet.
- **There is one reality for rules,** not one on each side.
- **Rules use the desired and the reported state.** They can do more than switch on and off.

## Proposal

**A rule exists only in EvolOS.** EvolOS decides where it runs: on a device if possible, otherwise on the PC.

**Home Assistant gives facts and carries out wishes, but decides nothing.** A fact, such as "somebody is at home", is valid for a limited time. Each rule says what holds without it. A wish, such as "music quieter", has a reported state like everything else. The [documented interface](https://developers.home-assistant.io/docs/api/websocket/) of Home Assistant offers what this needs.

**What Home Assistant automates already is shown as foreign.** EvolOS warns if two sides switch the same thing. The AI can translate one automation at a time. After a person agreed, the old one is switched off, not kept in step.

**Home Assistant is an adapter like any other.** Its names and types stay inside the adapter, so it can go without changing a rule. Matter, Zigbee, ESPHome and MQTT can each become an adapter too.

**The AI builds rules in the chat.** It asks, proposes and never activates anything itself. Fixed code checks a rule and plays it through with the code of the device before a person agrees.

**An emergency network keeps devices together when the Wi-Fi fails.** One of them opens a normal Wi-Fi, in an order that was set before. Its name and password are random for each home and handed out while pairing. The connections inside stay the same.

## Alternatives

- **EvolOS as an integration in Home Assistant.** Easier to begin with, because Home Assistant already has the interface and the devices. But the rules and the views would live there.
- **Rules on both sides, kept in step.** Two languages for rules that do not fit each other, and two places that can change them.
- **ESP-NOW as the emergency network.** It needs no access point, but only chips of Espressif speak it.
- **A mesh.** It reaches further, but we found no support for it in the library for the radio that we use. Thread offers it on other chips.

## Consequences

- EvolOS replaces the automations of Home Assistant, and later its dashboards. Its many integrations stay needed for a long time.
- Rules that need Home Assistant stop, or go on without its facts, while the PC with EvolOS is off. Rules between devices do not.
- A home needs a center that runs for months. EvolOS is a prototype and cannot do that yet.
- Today, whoever switches an output stops its rule until somebody resumes it or the device starts again. A wish from another system needs a sender and an end first.

## Open

- **The phone.** EvolOS has only the screen of its PC and accepts no connections. Without a phone, it does not replace what people use today.
- Where the credentials for Home Assistant are kept, and which rights they give. The [file of keys](0025-models-in-the-cloud-and-keys.md) is a candidate.
- Which adapter comes first after Home Assistant. That depends on the devices that people have.
- How far the emergency network reaches, how long the change takes, and whether its members reach each other. This has to be measured with real devices.
- History and notifications.
