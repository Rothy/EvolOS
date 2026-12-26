# Sources

The MAG3110 measures the magnetic field in three directions.

| In the code | First source | Second source |
|---|---|---|
| Address, own number, registers, settings | [Driver of Espressif](https://github.com/espressif/esp-bsp/tree/master/components/mag3110), Apache-2.0 | [Data sheet](https://cdn.sparkfun.com/datasheets/Sensors/Magneto/MAG3110_v9.2.pdf), revision 9.2 |
| Ten counts for one microtesla | The data sheet, table of mechanical characteristics | None yet |

No code was taken over. The values are not calibrated. The board itself is magnetic, so they show changes but not where north is.
