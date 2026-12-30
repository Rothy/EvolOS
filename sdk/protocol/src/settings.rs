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
    /// A person wants the keys of this disk, which [`SettingsEvent::OtherKeys`]
    /// named, on the disk that EvolOS runs from.
    CopyKeys { disk: u32 },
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
    /// EvolOS runs from a disk of this PC, and the stick with this number has
    /// other keys. `None` as soon as that is over.
    OtherKeys(Option<u32>),
    /// The answer to [`SettingsRequest::CopyKeys`]. If it did not work, the
    /// keys are as they were.
    KeysCopied(bool),
    /// Whether the password of a Wi-Fi can be kept here for a restart from far away.
    /// It cannot until this says so.
    KeepsWifi(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Saving {
    /// Everything that was set is on the stick.
    Done,
    /// Settings last until the PC is switched off.
    Fails,
}
