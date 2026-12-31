//! Sound: the cell `sound` mixes, and a driver plays the result. The sound
//! itself is in shared memory, messages only say how far it is.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// Frames in a second. A frame has 16 bits for each of the two sides, the left
/// one first.
pub const SOUND_RATE: u32 = 48_000;

/// Frames in the shared memory of a driver. The first one follows the last one.
pub const SOUND_FRAMES: usize = 8192;

/// The same for a program that plays, about 0.7 seconds. The mixer takes 0.12 seconds
/// at once when the sound begins or goes on, and the rest is the time that a program
/// has for more, also while a model keeps the PC busy. A pause still works at once.
pub const PROGRAM_FRAMES: usize = 32_768;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeakerRequest {
    /// Comes with the handle of [`SOUND_FRAMES`] frames of memory, which the
    /// driver only reads. All frames are counted from here on.
    Share { output: u32 },
    /// The memory has all frames before this one. If the sound does not go on,
    /// the device rests afterwards, until there is more.
    Filled {
        output: u32,
        frames: u64,
        goes_on: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeakerEvent {
    /// An output is there. Its number is never used again.
    Output { output: u32, name: String },
    /// The device has played all frames before this one. `gaps` counts how many
    /// times it had nothing to play although the sound went on.
    Played { output: u32, frames: u64, gaps: u32 },
}

/// What a program that plays tells the cell `sound`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundRequest {
    /// Comes once with the handle of [`PROGRAM_FRAMES`] frames of memory.
    Share,
    /// Forgets everything that was not heard yet. All frames are counted from
    /// here on, and [`SoundEvent::Played`] repeats this number.
    Begin(u32),
    /// The memory has all frames before this one. The program may write a frame
    /// again as soon as the one [`PROGRAM_FRAMES`] later is due.
    Filled { frames: u64, goes_on: bool },
    /// Rests at once, or goes on where it was.
    Pause(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundEvent {
    /// All frames before `taken` can be written again, and a person has heard
    /// those before `heard`.
    Played { begin: u32, taken: u64, heard: u64 },
}

/// What a person changes for everything that plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MixerRequest {
    /// From 0 to 100.
    Volume(u8),
    Mute(bool),
    /// Plays a short melody.
    Try,
}

/// Comes whenever it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MixerState {
    /// The names of the devices that play. Empty if this PC has none.
    pub outputs: Vec<String>,
    pub volume: u8,
    pub is_muted: bool,
    pub is_trying: bool,
    /// How many times a device had nothing to play although the sound went on.
    pub gaps: u32,
}
