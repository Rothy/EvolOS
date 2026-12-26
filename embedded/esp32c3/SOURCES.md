# Sources

| In the code | Source |
|---|---|
| Rules for pins in `board.rs` | [GPIO table of ESP-IDF](https://docs.espressif.com/projects/esp-idf/en/stable/esp32c3/api-reference/peripherals/gpio.html) for pins 12 to 19. Strapping pins 2, 8 and 9, pins 20 and 21 and pin 11 from the description of the chip in [`esp-metadata-generated`](https://crates.io/crates/esp-metadata-generated) 0.7.0 |
| Registers, memory layout, watchdog, reasons of a reset | [`esp-hal`](https://crates.io/crates/esp-hal) 1.3.0, by the manufacturer. We write to no register ourselves |
| Wi-Fi | [`esp-radio`](https://crates.io/crates/esp-radio) 1.0.0-rc.0, a release candidate. It contains closed parts of the manufacturer, see [LICENSING.md](../../LICENSING.md) |
| Partition table at `0x8000` | Read back from a board. The bootloader of `espflash` 4.7.0 looks for it there |

Only `esp-metadata-generated` says that pin 11 can belong to the memory. It stays refused until somebody needs it and has checked their board.
