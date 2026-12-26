# Sources

The HTS221 measures temperature and humidity.

| In the code | First source | Second source |
|---|---|---|
| Address, registers, own number, calibration | [Driver of ST](https://github.com/STMicroelectronics/hts221-pid), `hts221_reg.h` and `hts221_reg.c`, BSD-3-Clause | [Driver of Espressif](https://github.com/espressif/esp-bsp/tree/master/components/hts221), Apache-2.0 |
| Bit 7 of the register to read several at once | Espressif, `hts221_read` | Tried on a board |

No code was taken over. The driver of Espressif drops what is behind the point when it reads the calibration. Ours keeps it.
