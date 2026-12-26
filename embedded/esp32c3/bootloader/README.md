# Bootloader for the ESP32-C3

The settings for the bootloader of [ESP-IDF](https://github.com/espressif/esp-idf) 6.1.1, which goes back to the old firmware if a new one fails. Why: [ADR 0028](../../../docs/adr/0028-updates-for-devices.md).

It has not been built and tried yet. With ESP-IDF installed, this builds it:

```text
idf.py bootloader
```
