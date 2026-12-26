//! Files with language models on the stick from which EvolOS started. The
//! library asks, the storage answers.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// Ids are like those of the library. One file is written at a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelFilesRequest {
    /// Makes room for a new file. Answered by [`ModelFilesEvent::Ready`].
    Create {
        id: String,
        bytes: u32,
        /// The PC needs that much memory altogether.
        memory_mib: u32,
    },
    /// The next bytes of the new file, at most [`crate::MAX_TEXT`].
    Write(Vec<u8>),
    /// Reads the whole new file from the stick again.
    ReadBack,
    /// Everything was read and is right. Only now the file counts.
    Keep,
    /// Forgets the new file, if there is one. Always answered by
    /// [`ModelFilesEvent::Dropped`].
    Drop,
    /// Runs this model now and after every start. Empty for the one that came
    /// with EvolOS.
    Use { id: String },
    /// Not for the model that runs.
    Remove { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelFilesEvent {
    /// All files that are complete. Replaces the list before.
    Files(Vec<StickModel>),
    /// Free bytes for more files.
    Room(u64),
    /// What the last [`ModelFilesRequest::Use`] said.
    Chosen(String),
    Running(RunningModel),
    /// Now [`ModelFilesRequest::Write`] can follow.
    Ready,
    /// So many bytes are on the stick. Comes now and then, and at the end.
    Written(u32),
    /// The next bytes that were asked for with [`ModelFilesRequest::ReadBack`].
    Data(Vec<u8>),
    Kept,
    Dropped,
    /// What was asked for last with this id does not happen. A new file is
    /// forgotten.
    Failed {
        id: String,
        no_room: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickModel {
    pub id: String,
    pub bytes: u32,
    /// The PC needs that much memory altogether.
    pub memory_mib: u32,
}

/// What the cell that runs the model asks the storage. It can only ask for the
/// file of [`RunningModel::id`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelFileRequest {
    /// Begins with the first byte. Answered by [`ModelFileEvent::File`].
    Open,
    /// Puts the next bytes into the window. Answered by
    /// [`ModelFileEvent::Part`].
    Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelFileEvent {
    /// Comes with the window, memory in which one part after the other appears.
    File {
        bytes: u32,
    },
    /// So many bytes are at the start of the window, until the next request.
    Part(u32),
    Failed(StartProblem),
}

/// The model that runs or is about to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningModel {
    /// Empty for the one that came with EvolOS, nothing if no model runs.
    pub id: Option<String>,
    /// The one that should run, and why it does not.
    pub problem: Option<(String, StartProblem)>,
    /// The stick has the one that came with EvolOS.
    pub has_included: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartProblem {
    /// The file is not there or not complete.
    Missing,
    /// This PC has too little memory for it.
    Memory,
    /// The stick could not be read.
    Unreadable,
}
