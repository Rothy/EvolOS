//! The cell `player` turns the file that the storage lends it into sound.

use alloc::string::String;
use serde::{Deserialize, Serialize};

/// Endings of the files that the player understands.
pub const PLAYABLE: [&str; 5] = ["mp3", "flac", "ogg", "oga", "wav"];

/// Letters of the words that a file says about itself.
pub const MAX_TITLE: usize = 100;

/// Everything concerns the file that is open. A new one plays at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerRequest {
    Play,
    Pause,
    /// In milliseconds from the beginning.
    Jump(u64),
}

/// Comes whenever it changes, and about four times a second while it plays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerState {
    /// The number of the file, `None` if none is open.
    pub file: Option<u32>,
    /// Empty if the file does not say it.
    pub title: String,
    pub artist: String,
    /// What a person has heard, in milliseconds.
    pub position: u64,
    /// `None` while or if that is not known.
    pub length: Option<u64>,
    pub playing: Playing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Playing {
    #[default]
    Opens,
    Plays,
    Pauses,
    /// The end was heard.
    Ended,
    Failed(PlayerProblem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerProblem {
    /// The stick is gone or cannot be read.
    Unreadable,
    /// It is damaged, or no sound that the player understands.
    Unknown,
}
