# EvolOS Embedded

A small firmware of our own for microcontrollers. What is connected to a device is data, so the same firmware switches a lamp here and reads a door there. Why it is built this way: [ADR 0025](../docs/adr/0025-evolos-embedded.md).

**Today:** It runs on the ESP32-C3. Over a USB cable, a development PC describes what is connected, switches outputs, reads inputs and asks for chip, version, free memory and the reason of the last start. There is no Wi-Fi, no update over the network and no connection to EvolOS yet.

| Folder | Content |
|---|---|
| [`core/`](core) | What a device does on every chip, without any hardware. Tested on your PC |
| [`esp32c3/`](esp32c3) | Pins, memory and start of this chip. Another chip gets a folder next to it |
| [`cable/`](cable) | The tool for the development PC |
| [`../sdk/device/`](../sdk/device) | The messages between both |

## Try it

You need a board with an ESP32-C3, a USB cable that carries data, and [`espflash`](https://github.com/esp-rs/espflash/releases) on the `PATH` or its path in the environment variable `ESPFLASH`. **Installing replaces what is on the board.**

```text
python tools/embedded.py esp32c3
cargo run --target x86_64-pc-windows-gnu -p evolos-cable -- about
```

`--target` is the one of your PC, `rustc -vV` shows it as `host`. With several boards, both need `--port`, for example `--port COM5`. The other commands of the tool:

```text
describe embedded/cable/boards/super-mini.toml
functions
switch light on
read button
watch button
```

[`boards/`](cable/boards) has two descriptions for the ESP32-C3 Super Mini that need nothing connected.

## What you can rely on

- After every start, also after a crash, each output goes to the state its description calls `safe`. Between the reset and that moment, a pin is open. If this matters, for example for a motor, add a resistor that holds it.
- A firmware that no longer reacts is started again after five seconds.
- Pins that the chip needs itself are refused. Pins with a second task are allowed, with a note.
- A description is used only as a whole. If one part is wrong or saving fails, nothing changes. A power cut while saving leaves the old one.
- The state in an answer is measured at the pin.

Whoever holds the cable may do everything. Rights come with [pairing](https://github.com/Rothy/EvolOS/issues/9), before a device can be reached over a network.

## Tested boards

| Board | Chip | Tested | Result |
|---|---|---|---|
| ESP32-C3 Super Mini | ESP32-C3, revision 0.4, 4 MB | 2026-12-25, over USB | Installing, describing, switching and reading back, restart, a crash and a hang on purpose. Not looked at by a person yet: LED and button |

The checks need no board. They cannot show whether a real one works, so please report yours.
