# ADR 0028: A device tries a new firmware and goes back if nobody reaches it

- **Status:** Accepted
- **Date:** 2026-12-26

## Context

[ADR 0029](0029-evolos-embedded.md) says that updates come over the network, are signed, and that a device returns to the old firmware if the new one does not start. A device can hang behind a wall. If an update breaks it, somebody has to get it out.

The memory of a device has two places for the firmware. Which one starts is decided by the bootloader of the manufacturer, a small program that runs first. The one that `espflash` installs always starts the new firmware, even if it crashes each time.

The device and the [tool for the cable](../../embedded/cable) can do what follows. [EvolOS sends updates too](0055-firmware-from-evolos.md).

## Decision

**A new firmware is on trial.** It starts once. It stays when an owner reaches it over the network or somebody asks it over the cable. If it crashes, hangs, loses power or is not reached within five minutes, the old one starts again. So a firmware that runs but cannot join the Wi-Fi goes back too.

**The bootloader is a ready-made one of the manufacturer that can go back.** It comes from the package with which Arduino builds for the chip. The file is [in the repository](../../embedded/espressif/bootloader), and a script shows that it comes from there. Our firmware compares the one on the chip with it. If it is another one, the device takes no update.

**Only signed firmware is taken.** The signature is Ed25519 over chip, version, length and the SHA-256 of the firmware. The device checks it before it writes anything, and reads the memory back before it starts something new.

**Which publishers a device trusts is data,** and only the cable changes it. Pairing adds the PC or the [EvolOS](0055-firmware-from-evolos.md) that pairs. So whoever builds their own firmware needs no key of ours, and a copy of our website can have its own.

**An update needs the right to develop** as well. A signature alone starts nothing.

**We write the choice for the bootloader ourselves,** in [`choice.rs`](../../embedded/core/src/choice.rs). The library for the chip does not look at whether a firmware failed. After a failed update, it would overwrite the entry of the working one, and the way back would be gone.

## Alternatives

- **A bootloader of our own in Rust.** It would be a new program in the one place that no update can repair. The one of the manufacturer runs on very many devices.
- **Building the one of the manufacturer ourselves.** We could look at every line of it. But it needs a large set of tools for every type of chip, and the settings would be the same.
- **Counting failed starts in the firmware.** It does not help against a firmware that crashes before it can count.
- **No signature, because the connection is encrypted already.** Then every PC with the right to develop could be misled by a changed download.
- **One fixed key in the firmware.** Nobody else could publish a firmware, and a lost key could not be replaced.

## Measured

On two ESP32-C3, on 2026-12-26, over the cable unless it says something else:

| Case | Result |
|---|---|
| Good firmware, 662 KB | Sent and checked in 8 s, runs and stays |
| The largest that fits, 1984 KB | 19 s |
| It crashes at the start | Back after 4 s at most |
| It hangs at the start | Back after 9 s at most |
| Power lost while sending | The old one runs, and the next update works |
| Power lost during the trial | Back |
| Nobody reaches it | Back after five minutes |
| Good firmware over Wi-Fi | Sent in 14 s, runs and stays. Network, owners and functions are kept |
| It crashes, over Wi-Fi | Back, and reachable over Wi-Fi again |
| Signed by somebody unknown | Refused |

A reset of the chip stood in for the lost power. On an ESP32, a good firmware of 717 KB took 80 s over its slower cable and stayed, and one that crashes went back.

The first tries on the board found three mistakes in our own code that the tests on the PC had not shown. The tests cover two of them now. The third was the time for the last check, which was too long for a large firmware.

## Consequences

- We trust a file that the manufacturer built. It is the same trust as in the closed parts for Wi-Fi.
- The ESP32 has its own file from the same release. There are packages for other chips too, for example the ESP32-C6. We have not looked at those yet.
- A new bootloader reaches a device only over the cable. New firmware has to recognize the old one too.
- Devices that were installed with `espflash` alone need the cable once more.
- The firmware grows by about 80 KB for the signature and the update.
- An older firmware with a valid signature can be installed again. This is wanted for going back by hand, but it also brings back old mistakes.
- A new firmware must not change the form of what is saved before it is called good. Otherwise the old one cannot read it.
- The private key of a publisher lies readable in the folder of the user, as the other one does.

## Open

- How somebody who downloads a published firmware can check where it comes from. Nobody should have to hold a key for it, see [ADR 0055](0055-firmware-from-evolos.md). Until then there is no published firmware.
