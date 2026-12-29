# EvolOS Embedded on processors of Texas Instruments

The first steps on the AM335x, a processor with a Cortex-A8 that is in many devices from about 2012 on. The first device is the [Raumfeld Connector 2](../../upcycling/raumfeld/connector-2/README.md).

**Today:** it starts, stops the watchdog, lets two lights take turns and writes one line to the serial port. It has no network and does not use [`core/`](../core) yet. Tested only in QEMU.

| File | Content |
|---|---|
| [`src/lib.rs`](src/lib.rs) | What the lights say. Tested on your PC |
| [`src/am335x.rs`](src/am335x.rs) | The registers of the processor, from the [sources](SOURCES.md) |
| [`src/main.rs`](src/main.rs) | The start |
| [`../../tools/connector2.py`](../../tools/connector2.py) | Builds the file for the stick |

`python tests/connector2_test.py` checks the file as the bootloader would, and runs the program in QEMU.
