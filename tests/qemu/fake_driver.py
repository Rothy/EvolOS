"""What a person and a strong model bring along for the driver of a card reader.
The numbers are from the specification "Device Class: Smart Card, CCID",
revision 1.1, which `usb-ccid` of QEMU follows."""

DEVICE = ("-device", "usb-ccid")

GUESS = """I think this is a reader for chip cards. EvolOS can show whether a card is in it.
Is that right?

BUILD
"""

# Out of reach in the test, so the model works from what it knows.
FILES = "sys/dev/usb/usbdi.h\n"

DESCRIPTION = """# Card reader

It takes messages with a header of 10 bytes and answers each one.

- `GET_SLOT_STATUS` = 0x65 asks for a slot [CCID, PC_to_RDR_GetSlotStatus]
- `SLOT_STATUS` = 0x81 is the answer [CCID, RDR_to_PC_SlotStatus]

The lowest two bits of byte 7 in the answer are 2 if there is no card. The standard
names no request that changes the reader for good.

BUILD
"""

CHECK = """Nothing found.

PASS
"""

PROGRAM = """// Card readers (CCID): tells whether there is a card.
const GET_SLOT_STATUS = 0x65; // CCID, PC_to_RDR_GetSlotStatus
const SLOT_STATUS = 0x81; // CCID, RDR_to_PC_SlotStatus
const NO_CARD = 2; // CCID, byte 7 of the answer

let toReader = 0;
let fromReader = 0;
let sequence = 0;
let last = null;

function ask(patience) {
  sequence = (sequence + 1) % 256;
  const question = [GET_SLOT_STATUS, 0, 0, 0, 0, 0, sequence, 0, 0, 0];
  if (!usb.write(toReader, question)) {
    log.write("The reader refuses the question.");
    return null;
  }
  let answer = usb.read(fromReader, 64, patience);
  // An answer that was late belongs to an earlier question.
  while (answer && answer[6] !== sequence) answer = usb.read(fromReader, 64, patience);
  if (!answer || answer[0] !== SLOT_STATUS) return null;
  return (answer[7] & 3) !== NO_CARD;
}

function start() {
  for (const it of usb.endpoints()) {
    if (it.kind === "bulk" && it.address < 0x80) toReader = it.address;
    if (it.kind === "bulk" && it.address >= 0x80) fromReader = it.address;
  }
  return ask(3000) !== null;
}

function round() {
  const hasCard = ask(200);
  if (hasCard !== null && hasCard !== last) {
    log.write(hasCard ? "There is a card." : "The slot is empty.");
    last = hasCard;
  }
  time.wait(200);
}
"""

REVIEW = """1. `round` asks for the slot five times in a second. Once would be enough.

PASS
"""

# One byte is missing, so the reader refuses the question.
BROKEN = PROGRAM.replace("sequence, 0, 0, 0]", "sequence, 0, 0]")
assert BROKEN != PROGRAM


def in_block(text: str, program: str) -> str:
    return f"{text}\n\n```js\n{program}```\n"
