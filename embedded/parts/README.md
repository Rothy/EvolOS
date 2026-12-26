# Parts

Drivers for parts that hang on the bus of a microcontroller, such as sensors. A driver knows neither the chip nor the board, so it works on all of them. Drivers for computers are in [`drivers/`](../../drivers).

**A new part gets a folder in [`src/`](src)** with its driver, its tests and a `SOURCES.md`, one line in the list `KNOWN` and one in `Driver`, both in [`lib.rs`](src/lib.rs). Look for a package that uses `embedded-hal` first, as for the [screen](src/ssd1306). The [rules for drivers written with an AI](../../drivers/README.md#rules-for-drivers-written-with-an-ai) apply.

| Part | What it is | Driver |
|---|---|---|
| HTS221 | Temperature and humidity | [Yes](src/hts221) |
| SSD1306 | Screen with 128 times 64 dots | [Yes](src/ssd1306) |
| BH1750 | Light | [Yes](src/bh1750) |
| FBM320 | Air pressure and temperature | [Yes](src/fbm320) |
| MPU6050 | Acceleration and rotation | [Yes](src/mpu6050) |
| MAG3110 | Magnetic field | [Yes](src/mag3110) |

**A part is certain only if it says a number of its own.** Some have none. Then the address fits, but another part can have the same one.
