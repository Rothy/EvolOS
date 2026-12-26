# Sources

The MPU6050 measures acceleration and rotation in three directions.

| In the code | First source | Second source |
|---|---|---|
| Address, own number, registers, ranges, order of the values, counts for one unit | [Driver of Espressif](https://github.com/espressif/esp-bsp/tree/master/components/mpu6050), Apache-2.0 | [Package of Adafruit](https://github.com/adafruit/Adafruit_MPU6050), BSD |

No code was taken over. The rotation is not calibrated, so it is not exactly zero at rest. The chip also measures its own temperature, which says little about the room, so we leave it out.
