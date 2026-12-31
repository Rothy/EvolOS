# ADR 0030: Devices are paired over the cable and know each other by a key

- **Status:** Accepted
- **Date:** 2026-12-26

## Context

A device with [EvolOS Embedded](0029-evolos-embedded.md) can join a Wi-Fi network, but answers nothing there except a ping. Before it may switch something over the network, it has to know who asks, and EvolOS has to know which device answers. An address proves neither: another computer can get it, see [ADR 0014](0014-stronger-models-in-the-home-network.md).

Most devices have no screen and no keyboard. All of them have USB, and the first installation uses it anyway.

EvolOS can do this [over USB](0032-devices-over-usb.md), and so can the [tool for the cable](../../embedded/cable) on a PC.

## Decision

**The cable pairs.** The device is connected to the PC with EvolOS, and EvolOS asks whether it should belong to it. If the person agrees, both exchange their public keys over the cable, and EvolOS gives the device a name and its Wi-Fi. After that the cable is no longer needed. Whoever holds the cable owns the device, as with most routers. The same network never gives access.

**A key is the identity.** EvolOS and each device make their own key pair once, and a device makes a new one after it forgot everything. The private key never leaves the place where it was made. A new address, network or name changes nothing.

**Noise protects the connection.** The pattern is `Noise_IK_25519_ChaChaPoly_BLAKE2s`: EvolOS knows the key of the device beforehand, and the device learns from the first message who asks and compares it with its list. We use the library [`snow`](https://github.com/mcginty/snow) and invent no cryptography. Inside are the [messages](../../sdk/device/src/lib.rs) that already travel over the cable.

**Replaying a recorded first message must have no effect.** With this pattern it can be repeated by a stranger, so it never contains a request. Requests come only after the answer of the device.

**A device can have several owners,** at most four, each with its own rights: observe, control and develop. Only the cable adds or removes one. A device checks the rights itself, for every request:

| Right | What it allows |
|---|---|
| None needed | Ask what the device is and what is connected |
| Observe | Read inputs, outputs and the network |
| Control | Switch outputs |
| Develop | Change the description, the name, the network and the [firmware](0028-updates-for-devices.md), list the owners |

**Removing works from both sides.** EvolOS forgets the key of a lost device, and then refuses it. Over the cable, a device forgets all owners, its description, its name, its Wi-Fi and its own key, for example before it is sold. It needs a new key because whoever had it before could have read the old one.

**The connection uses TCP** on port 48630, which [nobody has registered](https://www.iana.org/assignments/service-names-port-numbers/). Each message follows its length in two bytes. The code for both sides is one library, [`sdk/secure`](../../sdk/secure), so EvolOS and a device cannot differ. A device has room for [four connections](0050-devices-talk-directly.md#consequences) at a time. It ends one without a request after 5 seconds, and later after 30 seconds of silence.

## How EvolOS does it

Before that, EvolOS [asks the device](0076-wi-fi-for-devices.md#evolos-asks-the-device-before-it-asks-the-person) what it is, so that a person knows what they agree to.

Then [`services/devices`](../../services/devices/src/pairing.rs) asks one step after the other over the cable, and shows which one it is at:

1. What the device is. A firmware that does not answer or speaks another version ends the pairing here. If a person agreed to a certain device, it has to have the same key.
2. The Wi-Fi: the one that the device has, one from the [file of keys](0076-wi-fi-for-devices.md), or one that the person types.
3. Its address in the network. A device that cannot join is not paired, because EvolOS could not reach it later.
4. Its key.
5. EvolOS as an owner, with all rights on the device. In EvolOS itself, only Observe is on, and [a person gives the rest](0027-device-management.md#rights).
6. EvolOS as somebody [whose firmware the device takes](0055-firmware-from-evolos.md).
7. The name.

EvolOS writes the device into its list only at the end. If pairing stops before, trying again is safe. The cell `devices` forgets the password of the Wi-Fi as soon as it was sent, and neither saves it nor writes it into its log.

A device that is in the list already can also get only a Wi-Fi over the cable. Then EvolOS stops after step 3 and changes nothing else.

[`tools/pair.py`](../testing.md#pair-with-a-pc) on a PC does the same for an EvolOS that is turned off.

## Measured

On an ESP32-C3 with the settings of our firmware, on 2026-12-26:

| | |
|---|---|
| Connecting, the part of the device | 0.31 s |
| Encrypting or decrypting a short message | 0.1 ms |
| Memory for one connection | about 0.5 KB, besides buffers |
| Firmware | 551 of 2032 KB, with pairing and IPv6 |
| From the PC over Wi-Fi: connect, ask and get the answer | 0.4 s |

## Alternatives

- **TLS with certificates.** EvolOS has TLS 1.3 already, but only for the side that connects. Each device would need a certificate, and somebody who issues it. For two sides that know each other, this adds parts without a gain.
- **A code to type or compare.** It needs no cable, but a method that withstands guessing, and a device that can show or knows a code. It can be added later and ends in the same exchange of keys.
- **The first one who asks owns the device.** Easy, and open to everybody in the network.
- **A shared password for all devices.** One stolen device would open all others.

## Consequences

- Whoever gets hold of a device can take it over with a cable. The keys of EvolOS stay safe, only this device is lost.
- The keys on the device are not encrypted, as its Wi-Fi password.
- EvolOS keeps its private key on the stick, readable for whoever has the stick. That is part of [issue 5](https://github.com/Rothy/EvolOS/issues/5).
- EvolOS needs secure random numbers for its key and for each connection. Some old PCs offer none, see [issue 1](https://github.com/Rothy/EvolOS/issues/1). They cannot pair, unless [the firmware gives the numbers](0061-random-numbers.md).
- Random numbers on the device can only be trusted while its radio is on, says the [manufacturer's library](https://docs.espressif.com/projects/rust/esp-hal/latest/). So it makes its key only then.
- `snow` was [audited once](https://github.com/trailofbits/publications/blob/bf5f47b1b4a53560e36b81655142329751230883/reviews/2024-03-agilebits-snow-securityreview.pdf), in 2024. An independent look at our use of it is still needed.

- **Somebody in the same network can keep the owners out for as long as they try,** by taking all places again and again. They cannot switch or read anything, and the cable and the device itself go on working.

## IPv6

Every device also has the IPv6 address for its own network (`fe80::`), made from the number of its chip. It never changes, so EvolOS finds the device again after the router gave it another IPv4 address.

**EvolOS uses IPv6 first** (since 2026-12-27, [issue 40](https://github.com/Rothy/EvolOS/issues/40)). It makes its own address in the same way, so both reach each other without a router that assigns addresses. If that fails, it tries the addresses of IPv4. The device tells all its addresses each time EvolOS connects, so EvolOS also learns the one of IPv6 of a device that was paired before. An address only says where to look. The key decides who it is.

It gets no IPv6 address for the internet. The network library asks a router for one only in the first seconds after the start, and keeps the old one after changing to another network. In the home network it would add nothing, and nobody from outside should reach a device directly.

## Open

- How EvolOS finds a device again if a Wi-Fi router blocks IPv6 between its devices and the IPv4 address has changed.
- Whether an owner may add another one from far away.
