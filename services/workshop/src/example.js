// Printers: tells when the paper runs out.
// Source of all numbers: USB Printer Class 1.1, chapter 4.2.
const FROM_INTERFACE = 0xA1;
const GET_PORT_STATUS = 1;
const PAPER_EMPTY = 1 << 5;

let wasEmpty = null;

function isEmpty() {
  const answer = usb.control(FROM_INTERFACE, GET_PORT_STATUS, 0, 0, 1);
  if (!answer || answer.length < 1) return null;
  return (answer[0] & PAPER_EMPTY) !== 0;
}

function start() {
  const empty = isEmpty();
  log.write(`Paper empty: ${empty}`);
  return empty !== null;
}

function round() {
  const empty = isEmpty();
  if (empty !== null && empty !== wasEmpty) {
    log.write(empty ? "The paper ran out." : "There is paper.");
    wasEmpty = empty;
  }
  time.wait(500);
}
