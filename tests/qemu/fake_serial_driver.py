"""What a person and a strong model bring along for the driver of a serial port on a
PCI card, whose registers are only in I/O ports. The numbers are from the public
data sheet of the PC16550D by National Semiconductor, which `pci-serial` of QEMU
follows."""

DEVICE = ("-chardev", "null,id=port", "-device", "pci-serial,chardev=port")
IDS = "1b36:0002"

GUESS = """I think this is a serial port on a card. EvolOS can use it to talk to old machines.
Is that right?

BUILD
"""

# Out of reach in the test, so the model works from what it knows.
FILES = "sys/dev/uart/uart_dev_ns8250.c\n"

DESCRIPTION = """# Serial port 16550

It has eight registers of one byte each, in I/O ports.

- `DATA` = 0 sends and receives, `STATE` = 5 has 0x01 for received [data sheet, 8.4]
- `MODEM` = 4 with 0x10 connects the port to itself, so nothing leaves the PC

BUILD
"""

CHECK = """Nothing found.

PASS
"""

PROGRAM = """// Serial ports 16550: sends one byte to itself, and nothing leaves the PC.
// Source of all numbers: data sheet of the PC16550D by National Semiconductor, 8.
const DATA = 0;
const MODEM = 4;
const TO_ITSELF = 0x10;
const STATE = 5;
const HAS_RECEIVED = 0x01;
const SAMPLE = 0x5A;

function start() {
  registers.write8(MODEM, TO_ITSELF);
  registers.write8(DATA, SAMPLE);
  for (let turn = 0; turn < 100; turn++) {
    if (registers.read8(STATE) & HAS_RECEIVED) {
      const heard = registers.read8(DATA);
      registers.write8(MODEM, 0);
      if (heard === SAMPLE) log.write("The port hears itself.");
      return heard === SAMPLE;
    }
    time.wait(1);
  }
  return false;
}

function round() {}
"""

REVIEW = """Nothing found.

PASS
"""
