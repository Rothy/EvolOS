# Bootloaders for chips of Espressif

There is one file per chip. It runs first after every start and chooses the firmware. If a new one fails, it goes back to the old one. The one that `espflash` brings does not, see [ADR 0028](../../../docs/adr/0028-updates-for-devices.md). [`tools/embedded.py`](../../../tools/embedded.py) installs it.

| | |
|---|---|
| Origin | The packages with which Arduino builds for the chip, [release 4.0.0](https://github.com/espressif/arduino-esp32/releases/tag/4.0.0). Which file in them is in [`tools/bootloader.py`](../../../tools/bootloader.py). Built by the manufacturer |
| Source | [ESP-IDF](https://github.com/espressif/esp-idf) 6.1.1, `051e4c4eb20`. The files call themselves `v6.1.1-dirty`, so they were built with changes that we have not looked at |
| License | [Apache-2.0](../../../LICENSES/Apache-2.0.txt), Espressif Systems |
| Changed by us | Only the form, from ELF to the image that the chip starts |

With the package, this compares its SHA-256 with the one in the release and shows whether our file comes from it:

```text
python tools/bootloader.py esp32c3 esp32c3-libs-4.0.0.zip --check
```

**The firmware recognizes the bootloader by its content** and otherwise takes no update. So whoever replaces a file has to let new firmware recognize the old one as well. Otherwise, devices that have it need the cable.
