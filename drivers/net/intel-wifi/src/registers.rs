//! Registers that all cards have, and their bits. `SOURCES.md` says where they
//! are from.

pub const CONFIG: usize = 0x000;
pub const CONFIG_CHIP: u32 = 0x0000_ff0f;
pub const CONFIG_WAKE: u32 = 1 << 19;
pub const CONFIG_IS_READY: u32 = 1 << 22;
pub const CONFIG_PREPARE: u32 = 1 << 27;
pub const CONFIG_WAKE_UP_PC: u32 = 1 << 28;

/// One byte, in 32 microseconds.
pub const GATHER: usize = 0x004;
pub const GATHER_TIME: u8 = 0x40;

pub const CAUSES: usize = 0x008;
pub const CAUSES_WANTED: usize = 0x00c;
pub const PROGRAM_RUNS: u32 = 1 << 0;
pub const RADIO_SWITCHED: u32 = 1 << 7;
pub const PROGRAM_FAILED: u32 = 1 << 25;
pub const CARD_FAILED: u32 = 1 << 29;
pub const TRANSFERS: usize = 0x010;
pub const TRANSFERS_RECEIVED: u32 = 1 << 30 | 1 << 17 | 1 << 16;

pub const RESET: usize = 0x020;
pub const RESET_ALL: u32 = 1 << 7;
pub const RESET_BUS_IS_QUIET: u32 = 1 << 8;
pub const RESET_QUIET_BUS: u32 = 1 << 9;

pub const CONTROL: usize = 0x024;
pub const CONTROL_CLOCK: u32 = 1 << 0;
pub const CONTROL_START: u32 = 1 << 2;
pub const CONTROL_STAY_AWAKE: u32 = 1 << 3;
pub const CONTROL_FALLS_ASLEEP: u32 = 1 << 4;
pub const CONTROL_SWITCH_WAKES: u32 = 1 << 26;
/// Off if a switch or a key of the PC turned the radio off.
pub const CONTROL_RADIO_ALLOWED: u32 = 1 << 27;

pub const REVISION: usize = 0x028;
pub const BUS: usize = 0x03c;
pub const BUS_NO_L0S: u32 = 1 << 1;
pub const HOST_FLAGS_CLEAR: usize = 0x05c;
pub const HOST_RADIO_OFF: u32 = 1 << 1;
pub const HOST_NO_COMMANDS: u32 = 1 << 2;
pub const MAILBOX: usize = 0x088;
pub const MAILBOX_ALIVE: u32 = 1 << 5;
pub const SHADOW: usize = 0x0a8;
pub const SHADOW_ON: u32 = 0x800f_ffff;
pub const CHICKEN: usize = 0x100;
pub const CHICKEN_NO_L0S: u32 = 1 << 23;
pub const HPET: usize = 0x240;
pub const HPET_VALUE: u32 = 0xffff_0000;
pub const LINK: usize = 0x250;
pub const LINK_STAYS: u32 = 1 << 31;

pub const INNER_READ_ADDRESS: usize = 0x40c;
pub const INNER_READ: usize = 0x41c;
pub const PART_WRITE_ADDRESS: usize = 0x444;
pub const PART_READ_ADDRESS: usize = 0x448;
pub const PART_WRITE: usize = 0x44c;
pub const PART_READ: usize = 0x450;
/// The place after the last entry of a queue, and the number of the queue above
/// it.
pub const QUEUE_END: usize = 0x460;
