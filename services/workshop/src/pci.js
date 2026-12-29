// Sound controllers: names the sound chips behind one.
// Source of all numbers: Intel High Definition Audio Specification 1.0a,
// chapter 3.3 for the registers, 4.4 for the rings and 7.3.4 for the parameters.
const VERSION = 0x02;
const GLOBAL_CONTROL = 0x08;
const IS_AWAKE = 1;
const CHIPS = 0x0E;
const COMMANDS = 0x40;
const COMMANDS_WRITTEN = 0x48;
const COMMANDS_CONTROL = 0x4C;
const COMMANDS_SIZE = 0x4E;
const ANSWERS = 0x50;
const ANSWERS_WRITTEN = 0x58;
const ANSWERS_BEFORE_INTERRUPT = 0x5A;
const ANSWERS_CONTROL = 0x5C;
const ANSWERS_SIZE = 0x5E;
const RUN = 2;
const ENTRIES = [2, 16, 256];
const GET_PARAMETER = 0xF0000;
const MAKER_AND_CHIP = 0;

let commands = 0;
let answers = 0;
let count = 0;
let asked = 0;
let answered = 0;

function waitFor(isReady) {
  for (let turn = 0; turn < 100; turn++) {
    if (isReady()) return true;
    time.wait(1);
  }
  return false;
}

// The highest size that both rings can have. Bits 4 to 6 name the sizes.
function chooseSize() {
  const possible = (registers.read8(COMMANDS_SIZE) & registers.read8(ANSWERS_SIZE)) >> 4;
  let size = 0;
  for (let one = 0; one < 3; one++) if (possible & (1 << one)) size = one;
  registers.write8(COMMANDS_SIZE, size);
  registers.write8(ANSWERS_SIZE, size);
  return ENTRIES[size];
}

function start() {
  log.write(`Version ${registers.read8(VERSION + 1)}.${registers.read8(VERSION)}`);
  registers.write32(GLOBAL_CONTROL, 0);
  if (!waitFor(() => !(registers.read32(GLOBAL_CONTROL) & IS_AWAKE))) return false;
  registers.write32(GLOBAL_CONTROL, IS_AWAKE);
  if (!waitFor(() => registers.read32(GLOBAL_CONTROL) & IS_AWAKE)) return false;
  // The chips have this time to report.
  time.wait(2);

  count = chooseSize();
  commands = memory.take(4096);
  answers = memory.take(4096);
  registers.write32(COMMANDS, commands);
  registers.write32(COMMANDS + 4, 0);
  registers.write32(ANSWERS, answers);
  registers.write32(ANSWERS + 4, 0);
  registers.write16(ANSWERS_BEFORE_INTERRUPT, 255);
  registers.write8(ANSWERS_CONTROL, RUN);
  registers.write8(COMMANDS_CONTROL, RUN);

  const chips = registers.read16(CHIPS);
  for (let chip = 0; chip < 15; chip++) {
    if (!(chips & (1 << chip))) continue;
    asked = (asked + 1) % count;
    memory.write32(commands + asked * 4, (chip << 28) | GET_PARAMETER | MAKER_AND_CHIP);
    registers.write16(COMMANDS_WRITTEN, asked);
  }
  log.write(asked ? "Asked the sound chips for their names." : "There is no sound chip.");
  return true;
}

function round() {
  const last = registers.read16(ANSWERS_WRITTEN) % count;
  while (answered !== last) {
    answered = (answered + 1) % count;
    const id = memory.read32(answers + answered * 8);
    const chip = memory.read32(answers + answered * 8 + 4) & 15;
    log.write(`Sound chip ${chip}: ${id.toString(16)}`);
  }
}
