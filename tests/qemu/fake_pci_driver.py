"""What a person and a strong model bring along for the driver of a network card
that EvolOS has no driver for. The numbers are from the public data sheet of the
RTL8139C by Realtek, which `rtl8139` of QEMU follows."""

ADDRESS = "52:54:00:81:39:01"
DEVICE = ("-device", f"rtl8139,mac={ADDRESS}")
IDS = "10ec:8139"
# An address that belongs to EvolOS and not to the program.
OUTSIDE = "0x100000"

GUESS = """I think this is a network card from Realtek. EvolOS can show its address and
whether it sends and receives. Is that right?

BUILD
"""

# Out of reach in the test, so the model works from what it knows.
FILES = "sys/dev/rl/if_rlreg.h\n"

DESCRIPTION = """# Network card RTL8139

It has 256 bytes of registers. It fetches what it sends from memory, and writes
what it receives into a ring in memory.

- `COMMAND` = 0x37, reset is 0x10, receive 0x08, send 0x04 [data sheet, registers]
- `SEND_STATE` = 0x10 and `SEND_FROM` = 0x20 are the first of four places for frames
- `RING` = 0x30 is the address of the ring

It can send to itself, which reaches no cable. The registers at 0x50 to 0x5F can
change its permanent memory, so the driver leaves them alone.

BUILD
"""

CHECK = """Nothing found.

PASS
"""

PROGRAM = """// Network cards RTL8139: sends itself a frame and looks whether it comes back.
// Source of all numbers: data sheet of the RTL8139C by Realtek, table of registers.
const ADDRESS = 0x00;
const SEND_STATE = 0x10;
const IS_SENT = 0x8000;
const SEND_FROM = 0x20;
const RING = 0x30;
const COMMAND = 0x37;
const RESET = 0x10;
const RECEIVE_AND_SEND = 0x0C;
const IS_EMPTY = 0x01;
const SENDING = 0x40;
const TO_ITSELF = 0x60000;
const RECEIVING = 0x44;
const OWN_ADDRESS = 0x02;
// The ring has 8 KiB and 16 bytes, and a frame may go on behind it.
const RING_BYTES = 8192 + 16 + 1536;
const FRAME_BYTES = 60;
// Each frame in the ring begins with its state and its length.
const HEAD = 4;

let isDone = false;

function waitFor(isReady) {
  for (let turn = 0; turn < 100; turn++) {
    if (isReady()) return true;
    time.wait(1);
  }
  return false;
}

function start() {
  const address = [0, 1, 2, 3, 4, 5].map((at) => registers.read8(ADDRESS + at));
  log.write("Address " + address.map((it) => it.toString(16).padStart(2, "0")).join(":"));
  registers.write8(COMMAND, RESET);
  if (!waitFor(() => !(registers.read8(COMMAND) & RESET))) return false;

  const ring = memory.take(RING_BYTES);
  const frame = memory.take(FRAME_BYTES);
  registers.write32(RING, ring);
  registers.write8(COMMAND, RECEIVE_AND_SEND);
  registers.write32(RECEIVING, OWN_ADDRESS);
  registers.write32(SENDING, TO_ITSELF);
  for (let at = 0; at < FRAME_BYTES; at++) memory.write8(frame + at, at < 12 ? address[at % 6] : at);
  registers.write32(SEND_FROM, frame);
  registers.write32(SEND_STATE, FRAME_BYTES);
  if (!waitFor(() => registers.read32(SEND_STATE) & IS_SENT)) return false;
  if (!waitFor(() => !(registers.read8(COMMAND) & IS_EMPTY))) return false;
  for (let at = 0; at < FRAME_BYTES; at++) {
    if (memory.read8(ring + HEAD + at) !== memory.read8(frame + at)) {
      log.write("The card sent something else.");
      return false;
    }
  }
  return true;
}

function round() {
  if (!isDone) log.write("The card sends and receives.");
  isDone = true;
}
"""

REVIEW = """1. `round` has nothing to do after its first turn.

PASS
"""

# It lets the card read memory that is not its own.
ESCAPES = PROGRAM.replace("(SEND_FROM, frame)", f"(SEND_FROM, {OUTSIDE})")
assert ESCAPES != PROGRAM
