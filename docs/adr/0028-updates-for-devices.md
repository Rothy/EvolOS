# ADR 0028: A device tries a new firmware and goes back if nobody reaches it

- **Status:** Proposed
- **Date:** 2026-12-26

## Context

[ADR 0025](0025-evolos-embedded.md) says that updates come over the network, are signed, and that a device returns to the old firmware if the new one does not start. A device can hang behind a wall. If an update breaks it, somebody has to get it out.

The memory of a device has two places for the firmware. Which one starts is decided by the bootloader of the manufacturer, a small program that runs first. The one that `espflash` installs always starts the new firmware, even if it crashes each time.

The device and the [tool for the cable](../../embedded/cable) can do what follows. The bootloader is not built yet, so every device still refuses an update. EvolOS itself cannot send one yet.

## Decision

**A new firmware is on trial.** It starts once. It stays when an owner reaches it over the network or somebody asks it over the cable. If it crashes, hangs, loses power or is not reached within five minutes, the old one starts again. So a firmware that runs but cannot join the Wi-Fi goes back too.

**The bootloader is the one of the manufacturer with one more setting.** The settings are in [`bootloader/`](../../embedded/esp32c3/bootloader). It carries a number by which our firmware recognizes it. Without it, the device takes no update.

**Only signed firmware is taken.** The signature is Ed25519 over chip, version, length and the SHA-256 of the firmware. The device checks it before it writes anything, and reads the memory back before it starts something new.

**Which publishers a device trusts is data,** and only the cable changes it. Pairing adds the PC that pairs. So whoever builds their own firmware needs no key of ours, and a copy of our website can have its own.

**An update needs the right to develop** as well. A signature alone starts nothing.

**We write the choice for the bootloader ourselves,** in [`choice.rs`](../../embedded/core/src/choice.rs). The library for the chip does not look at whether a firmware failed. After a failed update, it would overwrite the entry of the working one, and the way back would be gone.

## Alternatives

- **A bootloader of our own in Rust.** It would be a new program in the one place that no update can repair. The one of the manufacturer runs on very many devices.
- **Counting failed starts in the firmware.** It does not help against a firmware that crashes before it can count.
- **No signature, because the connection is encrypted already.** Then every PC with the right to develop could be misled by a changed download.
- **One fixed key in the firmware.** Nobody else could publish a firmware, and a lost key could not be replaced.

## Consequences

- Devices that were installed with `espflash` alone need the cable once more.
- The firmware grows by about 80 KB for the signature and the update.
- An older firmware with a valid signature can be installed again. This is wanted for going back by hand, but it also brings back old mistakes.
- A new firmware must not change the form of what is saved before it is called good. Otherwise the old one cannot read it.
- The private key of a publisher lies readable in the folder of the user, as the other one does.

## Open

- Who holds the key for the firmware that we publish, and how it is protected. Until then there is no published firmware.
- How the bootloader is built so that everybody gets the same file, and whether the file is part of the repository.
