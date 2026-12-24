//! Disks: a driver lends its blocks to the storage service.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// Bytes of a block, for every disk.
pub const BLOCK: usize = 512;

/// The most blocks that one request reads or writes.
pub const MANY_BLOCKS: usize = 128;

/// Every request gets one answer, in the same order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockRequest {
    Read {
        disk: u32,
        block: u64,
    },
    /// The data has [`BLOCK`] bytes.
    Write {
        disk: u32,
        block: u64,
        data: Vec<u8>,
    },
    /// Everything written so far has to survive a power cut.
    Flush {
        disk: u32,
    },
    /// Comes once with the handle of [`MANY_BLOCKS`] blocks of memory, which
    /// all following requests for many blocks use. A driver may refuse.
    Share,
    /// Reads blocks in a row into the shared memory.
    ReadMany {
        disk: u32,
        block: u64,
        count: u32,
    },
    /// Writes blocks in a row from the shared memory.
    WriteMany {
        disk: u32,
        block: u64,
        count: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockEvent {
    /// A disk is there. Its number is never used again, not even if it comes
    /// back.
    Disk {
        disk: u32,
        blocks: u64,
        name: String,
        /// Every wish to write fails.
        read_only: bool,
    },
    Gone {
        disk: u32,
    },
    Data(Vec<u8>),
    Done,
    Failed,
}
