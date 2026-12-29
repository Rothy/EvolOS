//! Registers of the card and their bits. `SOURCES.md` says where they are
//! from.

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
pub const CONTEXT: usize = 0x040;
pub const HOST_FLAGS_CLEAR: usize = 0x05c;
pub const HOST_RADIO_OFF: u32 = 1 << 1;
pub const HOST_NO_COMMANDS: u32 = 1 << 2;
pub const MAILBOX: usize = 0x088;
pub const MAILBOX_ALIVE: u32 = 1 << 5;
pub const RADIO: usize = 0x09c;
pub const SHADOW: usize = 0x0a8;
pub const SHADOW_ON: u32 = 0x800f_ffff;
pub const LATENCY: usize = 0x0d4;
/// 250 microseconds.
pub const LATENCY_AT_START: u32 = 0x80fa_80fa;
pub const CHICKEN: usize = 0x100;
pub const CHICKEN_NO_L0S: u32 = 1 << 23;
pub const HPET: usize = 0x240;
pub const HPET_VALUE: u32 = 0xffff_0000;
pub const LINK: usize = 0x250;
pub const LINK_STAYS: u32 = 1 << 31;

/// The new cards have another meaning for the first register at the start.
pub const NEW_BOOT: usize = 0x000;
pub const NEW_BOOT_START: u32 = 1 << 1;
pub const NEW_CONTEXT: usize = 0x118;
pub const LOADER: usize = 0x120;
pub const LOADER_SIZE: usize = 0x128;

pub const ADDRESS_OF_CARD: usize = 0x380;
pub const ADDRESS_OF_BOARD: usize = 0x388;

pub const INNER_READ_ADDRESS: usize = 0x40c;
pub const INNER_READ: usize = 0x41c;
pub const PART_WRITE_ADDRESS: usize = 0x444;
pub const PART_READ_ADDRESS: usize = 0x448;
pub const PART_WRITE: usize = 0x44c;
pub const PART_READ: usize = 0x450;
/// The number of the queue from bit 16, then the place after its last entry.
pub const QUEUE_END: usize = 0x460;
pub const FREE_END: usize = 0x1c80;

/// Registers of parts of the card, reached through a window.
pub mod part {
    pub const RECEIVE: u32 = 0x00a0_9820;
    pub const RECEIVE_STATE: u32 = 0x00a0_9808;
    pub const RECEIVE_NEW: u32 = 0x00a0_7880;
    pub const RECEIVE_STATE_NEW: u32 = 0x00a0_7824;
    pub const RECEIVE_IS_IDLE: u32 = 1 << 31;
    pub const RUN: u32 = 0x00a0_5c44;
    pub const INTERRUPTS: u32 = 0x00a0_5c00;
    pub const INTERRUPTS_BY_MESSAGE: u32 = 1 << 24;
    pub const BELL: u32 = 0x00a0_5c04;
    pub const BELL_EXTRA: u32 = 1 << 20;
    pub const PROTECTION: u32 = 0x00a0_4d00;
    pub const PROTECTION_ON: u32 = 1 << 12;
    pub const POWER_DEBUG: u32 = 0x00a0_3440;
    pub const POWER_PERSISTS: u32 = 1 << 12;
    pub const POWER: u32 = 0x00a0_3458;
    pub const POWER_GATES: u32 = 1 << 0;
    pub const POWER_SLEEP: u32 = 1 << 1;
    pub const POWER_ACTIVE: u32 = 1 << 10;
    pub const LATENCY: u32 = 0x00a0_3480;
    pub const LATENCY_ON: u32 = 0x00a0_348c;
    pub const LATENCY_ALL: u32 = 0xf;
    /// What the new cards add to the address of some parts.
    pub const NEW_OFFSET: u32 = 0x0030_0000;
}
