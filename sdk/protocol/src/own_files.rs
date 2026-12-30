//! Files that a person has on a stick, such as music. The program shows them,
//! and the storage lends the one that a person opens to a single cell. That cell
//! never hears which other files there are.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// More are not looked for.
pub const MAX_OWN_FILES: usize = 2000;

/// Endings that the program can ask for, and letters of one.
pub const MAX_ENDINGS: usize = 16;
pub const MAX_ENDING: usize = 5;

/// Letters of a name and of a folder. Longer ones are cut in the middle.
pub const MAX_FILE_NAME: usize = 120;
pub const MAX_FOLDER_NAME: usize = 80;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnFile {
    /// Never used again for another file.
    pub number: u32,
    /// Such as "Music/Summer", empty for the top one.
    pub folder: String,
    pub name: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OwnFilesRequest {
    /// Looks for files with these endings on everything that a person can plug
    /// in, and again whenever that changes. The endings are in small letters.
    Find(Vec<String>),
    /// Lends this file to the player, instead of the one before.
    Open(u32),
    /// Nobody needs the open one any more.
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OwnFilesEvent {
    /// All that were told before are gone.
    Begin,
    File(OwnFile),
    /// There are no others, or too many.
    End {
        is_all: bool,
    },
}

/// From the one cell that may read the open file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenFileRequest {
    /// The place is a multiple of [`crate::BLOCK`]. One answer comes, unless
    /// another file is open by then.
    Read { file: u32, at: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenFileEvent {
    /// Comes with the handle of [`crate::PIECE`] bytes of memory for the parts.
    /// `ending` is in small letters.
    Opened {
        file: u32,
        ending: String,
        bytes: u64,
    },
    /// So many bytes from this place are in the memory, at least one unless the
    /// file ends there.
    Part {
        file: u32,
        at: u64,
        bytes: u32,
    },
    /// The stick is gone or cannot be read.
    Failed {
        file: u32,
    },
    Closed,
}
