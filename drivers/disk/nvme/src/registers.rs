//! Registers of a controller. `SOURCES.md` names the source of every number.

/// 64 bits, read in two halves.
pub const CAP: usize = 0x00;
pub const CC: usize = 0x14;
pub const CSTS: usize = 0x1C;
pub const AQA: usize = 0x24;
pub const ASQ: usize = 0x28;
pub const ACQ: usize = 0x30;
pub const DOORBELLS: usize = 0x1000;

pub mod cap_low {
    /// Entries of the longest queue, minus one.
    pub const ENTRIES: u32 = 0xFFFF;
    /// In units of 500 ms.
    pub const TIMEOUT_SHIFT: u32 = 24;
}

pub mod cap_high {
    pub const STRIDE: u32 = 0xF;
    pub const NVM_COMMANDS: u32 = 1 << 5;
    /// 0 is a page of 4 KiB.
    pub const SMALLEST_PAGE: u32 = 0xF << 16;
}

pub mod cc {
    pub const ENABLE: u32 = 1 << 0;
    pub const NOTICE: u32 = 3 << 14;
    pub const POWER_GOES: u32 = 1 << 14;
    /// Two to the power of 6.
    pub const COMMANDS_OF_64_BYTES: u32 = 6 << 16;
    /// Two to the power of 4.
    pub const ANSWERS_OF_16_BYTES: u32 = 4 << 20;
}

pub mod csts {
    pub const READY: u32 = 1 << 0;
    pub const FATAL: u32 = 1 << 1;
    pub const NOTICE: u32 = 3 << 2;
    pub const AT_REST: u32 = 2 << 2;
}
