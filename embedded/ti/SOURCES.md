# Sources

| What | Source |
|---|---|
| Addresses of `UART0`, `WDT1`, `GPIO3`, the control module and the clocks | [AM335x Technical Reference Manual](https://www.ti.com/lit/ug/spruh73q/spruh73q.pdf), SPRUH73Q, chapter 2 |
| `CM_PER_GPIO3_CLKCTRL` | The same, 8.1.12.1.31 |
| Settings of a pin, `mii1_rx_dv` at 918h and `mii1_rx_clk` at 930h | The same, table 9-10 and 9.3.1.50 |
| Stopping the watchdog | The same, 20.4.3.8, 20.4.4.1.10 and 20.4.4.1.12 |
| `GPIO_OE`, `GPIO_CLEARDATAOUT`, `GPIO_SETDATAOUT` | The same, 25.4.1.16, 25.4.1.25 and 25.4.1.26 |
| `THR` and `LSR_UART` | The same, 19.5.1.1 and 19.5.1.19 |
| GPIO3 pins 4 and 10 are function 7 of their contacts | [AM335x data sheet](https://www.ti.com/lit/ds/symlink/am3358.pdf), pin attributes |
| The lights are at these pins, the speed of 720 MHz | [Sources of the Connector 2](../../upcycling/raumfeld/connector-2/SOURCES.md). Not confirmed by us |
| Header of the image, state of the processor at the start, the file system for descriptions | [U-Boot 2014.07](https://github.com/u-boot/u-boot/tree/v2014.07): `include/image.h`, `common/bootm.c`, `arch/arm/lib/bootm.c`, `arch/arm/cpu/armv7/cpu.c`, `fs/cramfs/cramfs.c`. Only read, no code was taken. The device has a changed version of it |
| Counter of steps, vectors | From memory, following the ARM Architecture Reference Manual ARMv7-A. Works in QEMU, still to be compared with the document |
