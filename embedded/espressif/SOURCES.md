# Sources

| In the code | Source |
|---|---|
| Rules for pins in `chip/esp32c3.rs` | [GPIO table of ESP-IDF](https://docs.espressif.com/projects/esp-idf/en/stable/esp32c3/api-reference/peripherals/gpio.html) for pins 12 to 19. Strapping pins 2, 8 and 9, pins 20 and 21 and pin 11 from the description of the chip in [`esp-metadata-generated`](https://crates.io/crates/esp-metadata-generated) 0.7.0 |
| Rules for pins and reasons of a reset in `chip/esp32.rs` | The description of the chip in `esp-metadata-generated` 0.7.0 and [`esp-hal`](https://crates.io/crates/esp-hal) 1.3.0. Pins 34 to 39 can only read. The firmware refuses them for now, because it has no rule for that |
| Pins of the ESP32-Azure IoT Kit | [Board support](https://github.com/espressif/esp-bsp/tree/master/bsp/esp32_azure_iot_kit) of the manufacturer, Apache-2.0 |
| Registers, memory layout, watchdog, reasons of a reset | [`esp-hal`](https://crates.io/crates/esp-hal) 1.3.0, by the manufacturer. We write to no register ourselves |
| Wi-Fi | [`esp-radio`](https://crates.io/crates/esp-radio) 1.0.0-rc.0, a release candidate. It contains closed parts of the manufacturer, see [LICENSING.md](../../LICENSING.md) |
| Transmit power in `radio.rs` | The documentation of `esp-radio` 1.0.0-rc.0: 20 dBm by default, and more than about 16 dBm lets some boards fail to sign in. 8.5 dBm [helped others](https://github.com/JarenKempton/time-switch/pull/5) with an ESP32-C3 Super Mini. 15 dBm is our step in between |
| Measuring in `chip/esp32c3.rs`, and how much a pin takes | [Data sheet of the ESP32-C3](https://www.espressif.com/sites/default/files/documentation/esp32-c3_datasheet_en.pdf) 2.5: the widest range ends at 2500 mV, and a capacitor of 100 nF at the pin. The converter and its correction are in `esp-hal` 1.3.0 |
| Listening in `ear.rs` | Receiver for pulses and serial port of `esp-hal` 1.3.0. How the speed follows from the pulses is our own idea |
| Partition table at `0x8000` | Read back from a board. The [bootloader](bootloader) looks for it there |

**Old versions of the ESP32:** `esp-hal` supports 3.0 and newer. We allow 1.0 as well, because it was tried on a board. The [known faults](https://docs.espressif.com/projects/esp-chip-errata/en/latest/esp32/) that 3.0 repaired concern external memory, both cores at the same time, and a restart by the watchdog if the memory starts slowly. The firmware uses neither external memory nor the second core.

Only `esp-metadata-generated` says that pin 11 can belong to the memory. It stays refused until somebody needs it and has checked their board.
