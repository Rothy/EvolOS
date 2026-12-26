# Sources

| In the code | Source |
|---|---|
| Commands, packets, checksum and answers in `rom.rs` | [Serial protocol](https://docs.espressif.com/projects/esptool/en/latest/esp32c3/advanced-topics/serial-protocol.html) of the manufacturer, checked against [`esptool`](https://github.com/espressif/esptool/tree/v5.1.0) 5.1.0, GPL-2.0-or-later. We only use the program that is in every chip, and load no other one |
| Registers and numbers of the chips in `chip.rs`, encryption and signature of the ESP32 in `look.rs` | `esptool/targets/` in `esptool` 5.1.0 |
| Both watchdogs of the ESP32-C3 in `visit.rs` | `disable_watchdogs` in `esptool/targets/esp32c3.py` |
| The wrong clock of the ESP32 in `visit.rs` | `get_rom_cal_crystal_freq` and `change_baud` in `esptool/targets/esp32.py` |
| Partition table, choice of the firmware and its description in `firmware.rs` | [ESP-IDF](https://github.com/espressif/esp-idf), `esp_flash_partitions.h` and `esp_app_desc.h`, Apache-2.0 |

**Written to:** the memory with the firmware, only by an order of a person, and the registers named above. Never the fuses, which cannot be changed back.

**Tried on real boards** on 2026-12-26: saving, replacing and putting back all 4 MB on an ESP32-C3 over its own USB and on an ESP32 1.0 behind a CP210x. The other chips are only recognized.
