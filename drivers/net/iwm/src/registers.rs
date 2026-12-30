//! Registers that only these cards have, and their bits. `SOURCES.md` says
//! where they are from.

pub use evolos_intel_wifi::registers::*;

/// In [`CAUSES`]: something is out of the memory of the PC.
pub const COPIED: u32 = 1 << 27;
/// In [`TRANSFERS`].
pub const TRANSFERS_COPIED: u32 = 3;

/// In [`GATHER`], for the cards that need their clock.
pub const GATHER_IN_CARD: u32 = 1 << 31;
/// In [`CHICKEN`].
pub const CHICKEN_NO_L0S_TIMER: u32 = 1 << 29;

pub const INNER_WRITE_ADDRESS: usize = 0x410;
pub const INNER_WRITE: usize = 0x418;

pub const KEEP_WARM: usize = 0x197c;

/// Where the entries of a queue are, in units of 256 bytes.
pub const fn queue_address(queue: usize) -> usize {
    match queue {
        0..16 => 0x19d0 + 4 * queue,
        16..20 => 0x1bf0 + 4 * (queue - 16),
        _ => 0x1b20 + 4 * (queue - 20),
    }
}

pub const RECEIVE_STATUS: usize = 0x1bc0;
pub const RECEIVE_PLACES: usize = 0x1bc4;
/// The place after the last free one.
pub const RECEIVE_END: usize = 0x1bc8;
pub const RECEIVE_NEXT: usize = 0x1bcc;
pub const RECEIVE: usize = 0x1c00;
/// 256 places of 4 KiB. The card tells at once, or after 17 times 32
/// microseconds, and does not wait for an empty buffer.
pub const RECEIVE_ON: u32 = 1 << 31 | 8 << 20 | 1 << 12 | 0x11 << 4 | 1 << 2;
pub const RECEIVE_INNER_END: usize = 0x1c08;
pub const RECEIVE_FLUSH: usize = 0x1c10;
pub const RECEIVE_STATE: usize = 0x1c44;
pub const RECEIVE_IS_IDLE: u32 = 1 << 24;

/// The channels that copy frames into the card.
pub const CHANNELS: usize = 8;
/// The channel that copies the program into the card.
pub const LOADING: usize = 9;
pub const LOADING_TO: usize = 0x19c8;
pub const LOADING_FROM: usize = 0x1900 + 8 * LOADING;
/// The length, and the highest bits of the address above it.
pub const LOADING_LENGTH: usize = LOADING_FROM + 4;
pub const LOADING_STATE: usize = channel(LOADING) + 8;
pub const LOADING_IS_READY: u32 = 1 << 20 | 1 << 12 | 3;

pub const fn channel(number: usize) -> usize {
    0x1d00 + 0x20 * number
}

pub const CHANNEL_ON: u32 = 1 << 31;
pub const CHANNEL_WITH_CREDIT: u32 = 1 << 3;
pub const CHANNEL_TELLS: u32 = 1 << 20;
pub const CHANNEL_STATE: usize = 0x1eb0;

pub const fn channel_is_idle(number: usize) -> u32 {
    1 << (16 + number)
}

pub const SEND_CHICKEN: usize = 0x1e98;
pub const SEND_CHICKEN_RETRY: u32 = 1 << 1;

/// Parts of the card behind the window.
pub mod part {
    pub const CLOCK_ON: u32 = 0x3004;
    pub const CLOCK_OFF: u32 = 0x3008;
    pub const CLOCK_OF_COPIES: u32 = 1 << 9;
    pub const POWER: u32 = 0x300c;
    pub const POWER_SOURCE: u32 = 3 << 24;
    pub const POWER_NO_EARLY_RESET: u32 = 1 << 22;
    pub const LINK: u32 = 0x3010;
    pub const LINK_NO_L1: u32 = 1 << 11;
    pub const PENDING: u32 = 0x301c;
    pub const PENDING_SWITCH: u32 = 1 << 28;

    pub const LOADER: u32 = 0xa0_1ff8;
    pub const LOADER_FAR: u32 = 1 << 0;

    pub const QUEUES_MEMORY: u32 = 0xa0_2c00;
    /// Where the lengths of the frames are, in units of 1 KiB.
    pub const QUEUES_LENGTHS: u32 = 0xa0_2c08;
    pub const QUEUES_RUN: u32 = 0xa0_2c10;
    pub const QUEUES_CONTROL: u32 = 0xa0_2da8;
    /// The queues start by themselves, and there are 31 of them.
    pub const QUEUES_AUTOMATIC: u32 = 1 << 18 | 1 << 0;
    pub const QUEUES_CHAINED: u32 = 0xa0_2e44;
    pub const QUEUES_JOINING: u32 = 0xa0_2e48;
    pub const QUEUES_ON: u32 = 0xa0_2e54;
    /// Of the first queue, which is for commands.
    pub const COMMANDS_NEXT: u32 = QUEUES_MEMORY + 0x68;
    pub const COMMANDS_STATE: u32 = QUEUES_MEMORY + 0x10c;

    pub const CLOCK: u32 = 0xa0_4068;
    pub const CLOCK_ALWAYS: u32 = 1 << 3;
}
