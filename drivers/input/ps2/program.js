// Driver for keyboards and mice at the old PS/2 controller. It does the same as
// the driver in src. Every constant has its source in SOURCES.md.

// Status of the controller, read from the command port.
const OUTPUT_FULL = 1 << 0;
const INPUT_FULL = 1 << 1;
const FROM_MOUSE = 1 << 5;
const NO_CONTROLLER = 0xFF;

// Commands for the controller.
const READ_SETTINGS = 0x20;
const WRITE_SETTINGS = 0x60;
const MOUSE_OFF = 0xA7;
const MOUSE_ON = 0xA8;
const KEYBOARD_OFF = 0xAD;
const KEYBOARD_ON = 0xAE;
const TO_MOUSE = 0xD4;

// Settings of the controller.
const INTERRUPTS = 0b11;
const TRANSLATE = 1 << 6;

// Commands for keyboard and mouse, and their answers.
const IDENTIFY = 0xF2;
const SAMPLE_RATE = 0xF3;
const SEND = 0xF4;
const STOP = 0xF5;
const DEFAULTS = 0xF6;
const ACKNOWLEDGED = 0xFA;
const HAS_WHEEL = 3;

// First byte of a movement.
const ALWAYS_SET = 1 << 3;
const LEFT = 1 << 4;
const DOWN = 1 << 5;
const OVERFLOW = 0xC0;

// More than keyboard and mouse can send between two rounds.
const BYTES_PER_ROUND = 64;

// USB key numbers for the codes 0x00 to 0x58. 0 stands for no key.
const KEYS = [
  0x00, 0x29, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0x2B,
  0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x28, 0xE0, 0x04, 0x16,
  0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x35, 0xE1, 0x31, 0x1D, 0x1B, 0x06, 0x19,
  0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0x55, 0xE2, 0x2C, 0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E,
  0x3F, 0x40, 0x41, 0x42, 0x43, 0x53, 0x47, 0x5F, 0x60, 0x61, 0x56, 0x5C, 0x5D, 0x5E, 0x57, 0x59,
  0x5A, 0x5B, 0x62, 0x63, 0x00, 0x00, 0x64, 0x44, 0x45,
];

// The same for codes after the byte 0xE0.
const EXTENDED = new Map([
  [0x1C, 0x58], [0x1D, 0xE4], [0x35, 0x54], [0x38, 0xE6], [0x47, 0x4A], [0x48, 0x52],
  [0x49, 0x4B], [0x4B, 0x50], [0x4D, 0x4F], [0x4F, 0x4D], [0x50, 0x51], [0x51, 0x4E],
  [0x52, 0x49], [0x53, 0x4C], [0x5B, 0xE3], [0x5C, 0xE7], [0x5D, 0x65],
]);

let isExtended = false;
// Rest of the pause key, which has a sequence of its own.
let skip = 0;
// Bytes of a movement of the mouse. It has 4 with a wheel and 3 without.
let packet = [];
let packetLength = 3;
let buttons = 0;

// Prepares the controller. Returns false if there is no keyboard and no mouse.
function start() {
  if (ports.read("command") === NO_CONTROLLER) return false;
  write("command", KEYBOARD_OFF);
  write("command", MOUSE_OFF);
  drain();
  write("command", READ_SETTINGS);
  const settings = answer(100);
  if (settings === null) return false;
  write("command", WRITE_SETTINGS);
  write("data", settings & ~INTERRUPTS | TRANSLATE);

  write("command", MOUSE_ON);
  const hasMouse = tellMouse(DEFAULTS);
  if (hasMouse) {
    // This sequence switches the wheel on.
    for (const rate of [200, 100, 80]) {
      tellMouse(SAMPLE_RATE);
      tellMouse(rate);
    }
    tellMouse(IDENTIFY);
    packetLength = answer(50) === HAS_WHEEL ? 4 : 3;
  }

  write("command", KEYBOARD_ON);
  // Some need a while after a start before they answer.
  const hasKeyboard = tellKeyboard(STOP) || tellKeyboard(STOP);
  drain();
  if (hasKeyboard) tellKeyboard(SEND);
  if (hasMouse) tellMouse(SEND);
  log.write(`keyboard ${hasKeyboard}, mouse ${hasMouse}`);
  if (!hasKeyboard && !hasMouse) return false;
  input.devices(hasKeyboard, hasMouse);
  return true;
}

// Passes on what keyboard and mouse have sent.
function round() {
  for (let count = 0; count < BYTES_PER_ROUND; count++) {
    const next = read();
    if (next === null) return;
    if (next.isMouse) mouseByte(next.byte);
    else keyboardByte(next.byte);
  }
}

// The next byte and whether it comes from the mouse, or null.
function read() {
  const status = ports.read("command");
  if (status === NO_CONTROLLER || !(status & OUTPUT_FULL)) return null;
  return { byte: ports.read("data"), isMouse: (status & FROM_MOUSE) !== 0 };
}

// Writes as soon as the controller has taken the byte before.
function write(port, value) {
  const end = time.now() + 100;
  while (ports.read("command") & INPUT_FULL && time.now() < end) time.wait(1);
  ports.write(port, value);
}

// Waits for a byte. Returns null if none comes.
function answer(milliseconds) {
  const end = time.now() + milliseconds;
  while (true) {
    // The computer can stand still for longer, so there is a look after it.
    const isLast = time.now() >= end;
    const next = read();
    if (next !== null) return next.byte;
    if (isLast) return null;
    time.wait(1);
  }
}

// Throws away what is left in the controller.
function drain() {
  for (let count = 0; count < 64; count++) {
    if (read() === null) return;
  }
}

function tellKeyboard(value) {
  write("data", value);
  return isAcknowledged();
}

function tellMouse(value) {
  write("command", TO_MOUSE);
  write("data", value);
  return isAcknowledged();
}

function isAcknowledged() {
  for (let count = 0; count < 8; count++) {
    const byte = answer(50);
    if (byte === null) return false;
    if (byte === ACKNOWLEDGED) return true;
  }
  return false;
}

function keyboardByte(byte) {
  if (skip > 0) {
    skip--;
    return;
  }
  if (byte === 0xE0) {
    isExtended = true;
    return;
  }
  if (byte === 0xE1) {
    skip = 2;
    return;
  }
  const code = byte & 0x7F;
  const usage = isExtended ? EXTENDED.get(code) : KEYS[code];
  isExtended = false;
  if (usage) input.key(usage, byte < 0x80);
}

function mouseByte(byte) {
  // Finds the start of a movement again after a lost byte.
  if (packet.length === 0 && !(byte & ALWAYS_SET)) return;
  packet.push(byte);
  if (packet.length < packetLength) return;
  const [flags, right, up, wheel = 0] = packet;
  packet = [];

  const x = right - (flags & LEFT ? 256 : 0);
  const y = up - (flags & DOWN ? 256 : 0);
  if (!(flags & OVERFLOW) && (x !== 0 || y !== 0)) input.move(x, -y);

  for (let button = 0; button < 3; button++) {
    const bit = 1 << button;
    if ((flags ^ buttons) & bit) input.button(button, (flags & bit) !== 0);
  }
  buttons = flags & 0b111;

  if (wheel !== 0) input.wheel(wheel < 128 ? -wheel : Math.min(256 - wheel, 127));
}
