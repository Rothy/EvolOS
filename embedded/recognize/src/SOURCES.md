# Sources

What the chips of Espressif answer before any firmware runs. It was tried on an ESP32 and an ESP32-C3. The numbers for the other chips come only from the sources.

| In the code | First source | Second source |
|---|---|---|
| Messages to the program from the factory: frames, commands, checksum, security information (`rom.rs`) | [Description of the protocol](https://github.com/espressif/esptool/blob/master/docs/en/advanced-topics/serial-protocol.rst) in esptool | [`loader.py`](https://github.com/espressif/esptool/blob/master/esptool/loader.py) in esptool, GPL-2.0-or-later |
| Number, name, address of the id and registers of each chip (`chip.rs`) | [`targets/`](https://github.com/espressif/esptool/tree/master/esptool/targets) in esptool, GPL-2.0-or-later | none |
| Order and length of the signals that restart a chip (`rom.rs`) | [`esp-pylib`](https://github.com/espressif/esp-pylib) 1.2.1, Apache-2.0 | [`reset.py`](https://github.com/espressif/esptool/blob/master/esptool/reset.py) in esptool, GPL-2.0-or-later |
| List of partitions and choice of the firmware (`firmware.rs`) | [`esp_flash_partitions.h`](https://github.com/espressif/esp-idf/blob/master/components/bootloader_support/include/esp_flash_partitions.h), Apache-2.0 | none |
| What a firmware says about itself (`firmware.rs`) | [`esp_app_desc.h`](https://github.com/espressif/esp-idf/blob/master/components/esp_app_format/include/esp_app_desc.h), Apache-2.0 | none |
| Numbers of USB devices (`usb.rs`) | [List of USB IDs](http://www.linux-usb.org/usb-ids.html), BSD-3-Clause or GPL-2.0-or-later | none |
| Name of an Azure Sphere board over USB (`usb.rs`) | Read from a board on 2026-12-26 | none |
| Azure Sphere takes only signed software | [Description by Microsoft](https://learn.microsoft.com/azure-sphere/product-overview/what-is-azure-sphere) | none |

No code was taken over.
