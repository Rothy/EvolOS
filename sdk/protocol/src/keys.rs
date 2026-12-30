//! Numbers of keys in the USB HID tables.

pub const A: u8 = 0x04;
pub const Z: u8 = 0x1D;
pub const DIGIT_1: u8 = 0x1E;
pub const DIGIT_0: u8 = 0x27;
pub const ENTER: u8 = 0x28;
pub const ESCAPE: u8 = 0x29;
pub const BACKSPACE: u8 = 0x2A;
pub const TAB: u8 = 0x2B;
pub const SPACE: u8 = 0x2C;
pub const CAPS_LOCK: u8 = 0x39;
pub const F1: u8 = 0x3A;
pub const F11: u8 = 0x44;
pub const HOME: u8 = 0x4A;
pub const PAGE_UP: u8 = 0x4B;
pub const DELETE: u8 = 0x4C;
pub const END: u8 = 0x4D;
pub const PAGE_DOWN: u8 = 0x4E;
pub const RIGHT: u8 = 0x4F;
pub const LEFT: u8 = 0x50;
pub const DOWN: u8 = 0x51;
pub const UP: u8 = 0x52;
pub const KEYPAD_ENTER: u8 = 0x58;
pub const LEFT_CONTROL: u8 = 0xE0;
pub const LEFT_SHIFT: u8 = 0xE1;
pub const LEFT_ALT: u8 = 0xE2;
pub const RIGHT_CONTROL: u8 = 0xE4;
pub const RIGHT_SHIFT: u8 = 0xE5;
pub const RIGHT_ALT: u8 = 0xE6;
/// The Windows key, which is the Command key on keyboards by Apple.
pub const LEFT_COMMAND: u8 = 0xE3;
pub const RIGHT_COMMAND: u8 = 0xE7;
/// What a window hears of both, after somebody pressed one of them alone.
pub const MENU: u8 = LEFT_COMMAND;
