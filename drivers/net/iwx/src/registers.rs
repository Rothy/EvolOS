//! Registers that only these cards have. `SOURCES.md` says where they are from.

pub use evolos_intel_wifi::registers::*;

pub const CONTEXT: usize = 0x040;
pub const RADIO: usize = 0x09c;
pub const LATENCY: usize = 0x0d4;
/// 250 microseconds.
pub const LATENCY_AT_START: u32 = 0x80fa_80fa;

/// The new cards have another meaning for the first register at the start.
pub const NEW_BOOT: usize = 0x000;
pub const NEW_BOOT_START: u32 = 1 << 1;
pub const NEW_CONTEXT: usize = 0x118;
pub const LOADER: usize = 0x120;
pub const LOADER_SIZE: usize = 0x128;

pub const ADDRESS_OF_CARD: usize = 0x380;
pub const ADDRESS_OF_BOARD: usize = 0x388;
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
}
