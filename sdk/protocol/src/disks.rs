//! What is on the disks of this PC, judged by fixed rules.

use crate::InnerDisk;
use alloc::string::String;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskInfo {
    /// Never used again for another disk.
    pub number: u32,
    pub name: String,
    pub bytes: u64,
    pub content: DiskContent,
    /// Its partitions in words.
    pub about: String,
    /// EvolOS started from it.
    pub is_start: bool,
    pub inside: Option<InnerDisk>,
}

/// The first one that applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiskContent {
    /// It could not be read well enough to be sure.
    Unknown,
    Windows,
    Linux,
    /// Something is on it.
    Data,
    /// Nothing at all was found.
    Empty,
}
