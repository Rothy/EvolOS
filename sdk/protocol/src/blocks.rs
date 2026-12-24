//! Disks: a driver lends its blocks to the storage service.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// Bytes of a block, for every disk.
pub const BLOCK: usize = 512;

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
