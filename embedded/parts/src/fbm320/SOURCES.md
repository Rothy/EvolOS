# Sources

The FBM320 measures air pressure and temperature.

| In the code | First source | Second source |
|---|---|---|
| Address, own number, registers, calibration, formula | [Driver of Espressif](https://github.com/espressif/esp-bsp/tree/master/components/fbm320), Apache-2.0 | [Data sheet](https://fmti.com.tw/fmti689/program_download/good/201702101732113548.pdf), revision 1.9, for everything but the formula |
| Reset, and that register 0xF4 starts as 0x0E or 0x4E | The data sheet, chapter 5 | 0xCE on a board |
| That a part with 0x0E needs another formula, and the last number of the formula | [Driver of the manufacturer](https://github.com/formosa-measurement-technology-inc/FMTI_fbm320_driver) | None |

On an ESP32-Azure IoT Kit, the part did not acknowledge the reset but did it.

No code was taken over. The driver of the manufacturer is GPL-2.0-only, so never copy from it. Only the two facts above come from there. The last number differs: Espressif adds 99,880 Pa, the manufacturer 100,000 Pa. We follow the manufacturer. The difference is 1.2 hPa, as much as ten meters of height.

A part of the first version is not used, because its values would be wrong.
