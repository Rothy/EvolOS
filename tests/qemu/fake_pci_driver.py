"""What a person and a strong model bring along for the driver of a network card
that EvolOS has no driver for. The numbers are from the public data sheet of the
RTL8139C by Realtek, which `rtl8139` of QEMU follows."""

ADDRESS = "52:54:00:81:39:01"
DEVICE = ("-device", f"rtl8139,mac={ADDRESS}")
IDS = "10ec:8139"
# An address that belongs to EvolOS and not to the program.
OUTSIDE = "0x100000"

GUESS = """I think this is a network card from Realtek. EvolOS can use it to go online.
Is that right?

BUILD
"""

# Out of reach in the test, so the model works from what it knows.
FILES = "sys/dev/rl/if_rlreg.h\n"

DESCRIPTION = """# Network card RTL8139

It has 256 bytes of registers. It fetches what it sends from memory, and writes
what it receives into a ring in memory.

- `COMMAND` = 0x37, reset is 0x10, receive 0x08, send 0x04 [data sheet, registers]
- `SEND_STATE` = 0x10 and `SEND_FROM` = 0x20 are the first of four places for frames
- `RING` = 0x30 is the address of the ring, `READ_UNTIL` = 0x38 the place in it
- `MEDIA` = 0x58 tells about the cable

It can send to itself, which reaches no cable. The registers at 0x50 to 0x5F can
change its permanent memory, so the driver leaves them alone.

BUILD
"""

CHECK = """Nothing found.

PASS
"""

PROGRAM = """// Network cards RTL8139: sends itself a frame first, then serves the network.
// Source of all numbers: data sheet of the RTL8139C by Realtek, table of registers.
const ADDRESS = 0x00;
const GROUPS = 0x08;
const SEND_STATE = 0x10;
const HAS_ROOM = 0x2000;
const IS_SENT = 0x8000;
const SEND_FROM = 0x20;
const PLACES = 4;
const RING = 0x30;
const COMMAND = 0x37;
const RESET = 0x10;
const RECEIVE_AND_SEND = 0x0C;
const IS_EMPTY = 0x01;
const READ_UNTIL = 0x38;
const SENDING = 0x40;
const TO_ITSELF = 0x60000;
const RECEIVING = 0x44;
// Its own address, groups and all, and a frame may go on behind the ring.
const OWN_FRAMES = 0x8E;
const MEDIA = 0x58;
const HAS_NO_CABLE = 0x04;
const RING_BYTES = 8192;
const BEHIND_RING = 16 + 1536;
const FRAME_BYTES = 60;
const FRAME_ROOM = 2048;
// Each frame in the ring begins with its state and its length.
const HEAD = 4;
const IS_GOOD = 1;
const CHECKSUM = 4;

let address = [];
let ring = 0;
let frames = 0;
let place = 0;
let next = 0;
let isDone = false;

function waitFor(isReady) {
  for (let turn = 0; turn < 100; turn++) {
    if (isReady()) return true;
    time.wait(1);
  }
  return false;
}

function send(length) {
  registers.write32(SEND_FROM + 4 * next, frames + FRAME_ROOM * next);
  registers.write32(SEND_STATE + 4 * next, length);
  next = (next + 1) % PLACES;
}

// Returns the length of the frame at this place, and goes behind it.
function take() {
  const head = memory.read32(ring + place);
  if (!(head & IS_GOOD)) throw new Error("The card received something broken.");
  const length = head >>> 16;
  place = ((place + HEAD + length + 3) & ~3) % RING_BYTES;
  return length - CHECKSUM;
}

function giveBack() {
  registers.write16(READ_UNTIL, (place - 16) & 0xFFFF);
}

function start() {
  address = [0, 1, 2, 3, 4, 5].map((at) => registers.read8(ADDRESS + at));
  log.write("Address " + address.map((it) => it.toString(16).padStart(2, "0")).join(":"));
  registers.write8(COMMAND, RESET);
  if (!waitFor(() => !(registers.read8(COMMAND) & RESET))) return false;

  ring = memory.take(RING_BYTES + BEHIND_RING);
  frames = memory.take(PLACES * FRAME_ROOM);
  registers.write32(RING, ring);
  registers.write32(GROUPS, 0xFFFFFFFF);
  registers.write32(GROUPS + 4, 0xFFFFFFFF);
  registers.write8(COMMAND, RECEIVE_AND_SEND);
  registers.write32(RECEIVING, OWN_FRAMES);
  registers.write32(SENDING, TO_ITSELF);
  for (let at = 0; at < FRAME_BYTES; at++) memory.write8(frames + at, at < 12 ? address[at % 6] : at);
  send(FRAME_BYTES);
  if (!waitFor(() => registers.read32(SEND_STATE) & IS_SENT)) return false;
  if (!waitFor(() => !(registers.read8(COMMAND) & IS_EMPTY))) return false;
  for (let at = 0; at < FRAME_BYTES; at++) {
    if (memory.read8(ring + HEAD + at) !== memory.read8(frames + at)) {
      log.write("The card sent something else.");
      return false;
    }
  }
  take();
  giveBack();
  registers.write32(SENDING, 0);
  return true;
}

function round() {
  if (!isDone) log.write("The card sends and receives.");
  isDone = true;
  network.card(address, !(registers.read8(MEDIA) & HAS_NO_CABLE));
  while (!(registers.read8(COMMAND) & IS_EMPTY)) {
    const from = ring + place + HEAD;
    network.receive(from, take());
    giveBack();
  }
  while (registers.read32(SEND_STATE + 4 * next) & HAS_ROOM) {
    const length = network.next(frames + FRAME_ROOM * next);
    if (!length) break;
    send(length);
  }
}
"""

REVIEW = """1. `round` stops the driver after a broken frame, and a reset would do.

PASS
"""

# It lets the card read memory that is not its own.
ESCAPES = PROGRAM.replace("4 * next, frames + FRAME_ROOM * next)", f"4 * next, {OUTSIDE})")
assert ESCAPES != PROGRAM

# It sends from the wrong place in its own memory.
BROKEN = PROGRAM.replace("4 * next, frames + FRAME_ROOM * next)", "4 * next, ring)")
assert BROKEN != PROGRAM
