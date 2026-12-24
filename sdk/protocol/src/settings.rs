//! What a program wants to find again after the PC was off.

use crate::DiskInfo;
use alloc::string::String;
use serde::{Deserialize, Serialize};

/// Names have small letters, digits and points.
pub const MAX_SETTING_NAME: usize = 32;

/// Values are one line of text.
pub const MAX_SETTING_VALUE: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingsRequest {
    /// An empty value forgets the setting.
    Set { name: String, value: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingsEvent {
    /// Saved earlier. Comes once, after connecting or as soon as the stick is
    /// read.
    Value {
        name: String,
        value: String,
    },
    /// Comes after every change of it.
    Saving(Saving),
    /// Whether the stick has the newest report about the hardware. It has not
    /// until this says so.
    ReportSaved(bool),
    /// Every saved setting was sent, or there is no place where any could be.
    /// Comes once.
    AllSent,
    /// What is on a disk. Replaces what this said before.
    Disk(DiskInfo),
    DiskGone {
        number: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Saving {
    /// Everything that was set is on the stick.
    Done,
    /// Settings last until the PC is switched off.
    Fails,
}
