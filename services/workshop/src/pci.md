- registers.read8(place), registers.read16(place) and registers.read32(place) return what a register holds. The place is the offset in the memory range of the device, and a multiple of the width.
- registers.write8(place, value), registers.write16(place, value) and registers.write32(place, value) set a register.
- memory.take(bytes) returns the address of new memory that the device can read and write, for its rings and buffers. The memory is empty, in one piece and below 4 GiB, and the address is a multiple of 4096. Give this address to the device.
- memory.read8(address), memory.write8(address, value) and the same with 16 and 32 reach this memory.

What EvolOS does for you: The memory range of the device is switched on, and so is its access to memory. The program cannot reach the PCI settings and needs none of them. Afterwards EvolOS switches the device off, so there is no function for the end. The device can be in any state when the program starts, so reset it through its registers first.

Limits: at most 1 MiB of memory for the device in all. It is never given back, so take it once, in start(). The device reaches no other memory. Interrupts do not arrive: keep them masked in the device and look at its status in each round. Registers in I/O ports cannot be reached.

Taboo are all registers that change an EEPROM, flash memory, fuses, the voltage or the clock. Reading an EEPROM is fine.
