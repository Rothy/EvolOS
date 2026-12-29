// A made-up camera, so its numbers are made up as well.
const TO_DEVICE = 0x40;
const FROM_DEVICE = 0xC0;
const GET_CHIP = 1;
const SET_SIZE = 2;
const SET_SENDING = 3;
const CHIP = 0x51;
const IS_LAST = 2;

function start() {
  const chip = usb.control(FROM_DEVICE, GET_CHIP, 0, 0, 1);
  log.write(`Chip: ${chip}`);
  if (!chip || chip[0] !== CHIP) return false;
  camera.modes([
    { width: 640, height: 480, format: "yuy2", rate: 15 },
    { width: 320, height: 240, format: "yuy2", rate: 30 },
  ]);
}

function begin(mode) {
  if (!usb.control(TO_DEVICE, SET_SIZE, mode, 0, [])) return false;
  return { interface: 0, setting: 1, endpoint: 0x81, head: 2, last: { byte: 1, mask: IS_LAST } };
}

function go() {
  usb.control(TO_DEVICE, SET_SENDING, 1, 0, []);
}

function end() {
  usb.control(TO_DEVICE, SET_SENDING, 0, 0, []);
}
